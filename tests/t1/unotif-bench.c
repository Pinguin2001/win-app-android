/*
 * SPIKE-10: feasibility and speed of a seccomp user-notification path translator
 * ("T1", SPEC §6.3.2) compared with native syscalls.
 *
 *   unotif-bench probe          check the kernel/LSM features T1 needs, print JSON-ish lines
 *   unotif-bench native  N PATH time N newfstatat()+openat()/close() calls natively
 *   unotif-bench t1      N PATH same, with the calls translated by a USER_NOTIF supervisor:
 *                               the guest path "/x" is served from "<ROOT>/x" (ROOT = BENCH_ROOT
 *                               env, default "/"), exactly what T1 does for the rootfs
 *
 * Run "native" under proot (proot -r / unotif-bench native ...) for the T0 number.
 * Builds with glibc (desktop) and bionic (NDK, for the spike APK). No dependencies.
 */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <linux/audit.h>
#include <linux/filter.h>
#include <linux/seccomp.h>
#include <signal.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/prctl.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/uio.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#if defined(__x86_64__)
#define ARCH_SELF AUDIT_ARCH_X86_64
#elif defined(__aarch64__)
#define ARCH_SELF AUDIT_ARCH_AARCH64
#else
#error unsupported arch
#endif

#ifndef SECCOMP_ADDFD_FLAG_SEND
#define SECCOMP_ADDFD_FLAG_SEND (1UL << 1)
#endif
#ifndef SECCOMP_FILTER_FLAG_NEW_LISTENER
#define SECCOMP_FILTER_FLAG_NEW_LISTENER (1UL << 3)
#endif
#ifndef SECCOMP_IOCTL_NOTIF_SET_FLAGS
#define SECCOMP_IOCTL_NOTIF_SET_FLAGS SECCOMP_IOW(4, __u64)
#endif
#ifndef SECCOMP_USER_NOTIF_FD_SYNC_WAKE_UP
#define SECCOMP_USER_NOTIF_FD_SYNC_WAKE_UP (1UL << 0)
#endif
#ifndef SYS_pidfd_open
#define SYS_pidfd_open 434
#endif
#ifndef SYS_pidfd_getfd
#define SYS_pidfd_getfd 438
#endif

static double now_ns(void)
{
	struct timespec ts;
	clock_gettime(CLOCK_MONOTONIC, &ts);
	return ts.tv_sec * 1e9 + ts.tv_nsec;
}

static int cmp_double(const void *a, const void *b)
{
	double x = *(const double *) a, y = *(const double *) b;
	return x < y ? -1 : x > y;
}

/* The measured workload: one stat and one open/close per iteration, timed separately. */
static void workload(int n, const char *path, const char *label)
{
	double *st = calloc(n, sizeof(double)), *op = calloc(n, sizeof(double));
	struct stat sb;

	for (int i = 0; i < n; i++) {
		double t0 = now_ns();
		if (syscall(SYS_newfstatat, AT_FDCWD, path, &sb, 0) != 0) {
			perror("newfstatat");
			exit(1);
		}
		double t1 = now_ns();
		int fd = (int) syscall(SYS_openat, AT_FDCWD, path, O_RDONLY | O_CLOEXEC, 0);
		if (fd < 0) {
			perror("openat");
			exit(1);
		}
		close(fd);
		double t2 = now_ns();
		st[i] = t1 - t0;
		op[i] = t2 - t1;
	}
	qsort(st, n, sizeof(double), cmp_double);
	qsort(op, n, sizeof(double), cmp_double);
	printf("{\"mode\":\"%s\",\"n\":%d,\"stat_p50_us\":%.2f,\"stat_p99_us\":%.2f,\"open_close_p50_us\":%.2f,\"open_close_p99_us\":%.2f}\n",
	       label, n, st[n / 2] / 1e3, st[n * 99 / 100] / 1e3, op[n / 2] / 1e3, op[n * 99 / 100] / 1e3);
	free(st);
	free(op);
}

static int install_listener(void)
{
	struct sock_filter f[] = {
		BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, arch)),
		BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, ARCH_SELF, 1, 0),
		BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW),
		BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, nr)),
		BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, SYS_newfstatat, 2, 0),
		BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, SYS_openat, 1, 0),
		BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW),
		BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_USER_NOTIF),
	};
	struct sock_fprog prog = { .len = sizeof(f) / sizeof(f[0]), .filter = f };

	if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0)
		return -errno;
	int fd = (int) syscall(SYS_seccomp, SECCOMP_SET_MODE_FILTER, SECCOMP_FILTER_FLAG_NEW_LISTENER, &prog);
	return fd < 0 ? -errno : fd;
}

/* Read a NUL-terminated string from the target's memory. */
static int read_path(pid_t pid, uint64_t addr, char *out)
{
	struct iovec local = { out, PATH_MAX }, remote = { (void *) (uintptr_t) addr, PATH_MAX };
	ssize_t n = process_vm_readv(pid, &local, 1, &remote, 1, 0);
	if (n <= 0) {
		/* The string may sit close to the end of a mapping: retry with a page-bounded read. */
		size_t chunk = 4096 - (addr & 4095);
		local.iov_len = remote.iov_len = chunk;
		n = process_vm_readv(pid, &local, 1, &remote, 1, 0);
		if (n <= 0)
			return -errno;
	}
	out[PATH_MAX - 1] = '\0';
	return memchr(out, '\0', (size_t) n) ? 0 : -ENAMETOOLONG;
}

/* Supervisor loop: serve newfstatat/openat on behalf of the child, translating paths. */
static void supervise(int lfd, const char *root)
{
	struct seccomp_notif *req = calloc(1, 4096);
	struct seccomp_notif_resp *resp = calloc(1, 4096);
	char guest[PATH_MAX], host[PATH_MAX + 256];

	for (;;) {
		memset(req, 0, sizeof(*req));
		if (ioctl(lfd, SECCOMP_IOCTL_NOTIF_RECV, req) != 0) {
			if (errno == EINTR)
				continue;
			break; /* child exited */
		}
		memset(resp, 0, sizeof(*resp));
		resp->id = req->id;
		int dirfd = (int) req->data.args[0];
		int err = read_path(req->pid, req->data.args[1], guest);
		if (err == 0 && (guest[0] != '/' || dirfd != AT_FDCWD)) {
			/* Relative paths would need the target's cwd/dirfd (pidfd_getfd); let the kernel run them. */
			resp->flags = SECCOMP_USER_NOTIF_FLAG_CONTINUE;
			ioctl(lfd, SECCOMP_IOCTL_NOTIF_SEND, resp);
			continue;
		}
		if (err == 0)
			snprintf(host, sizeof(host), "%s%s", strcmp(root, "/") == 0 ? "" : root, guest);
		/* TOCTOU guard: the request must still be pending. */
		if (ioctl(lfd, SECCOMP_IOCTL_NOTIF_ID_VALID, &req->id) != 0)
			continue;

		if (err != 0) {
			resp->error = err;
		} else if (req->data.nr == SYS_newfstatat) {
			struct stat sb;
			if (fstatat(AT_FDCWD, host, &sb, (int) req->data.args[3]) != 0) {
				resp->error = -errno;
			} else {
				struct iovec local = { &sb, sizeof(sb) }, remote = { (void *) (uintptr_t) req->data.args[2], sizeof(sb) };
				if (process_vm_writev(req->pid, &local, 1, &remote, 1, 0) != (ssize_t) sizeof(sb))
					resp->error = -EFAULT;
			}
		} else { /* openat */
			int fd = open(host, (int) req->data.args[2] | O_CLOEXEC, (mode_t) req->data.args[3]);
			if (fd < 0) {
				resp->error = -errno;
			} else {
				struct seccomp_notif_addfd addfd = {
					.id = req->id,
					.flags = SECCOMP_ADDFD_FLAG_SEND,
					.srcfd = (uint32_t) fd,
					.newfd_flags = ((int) req->data.args[2] & O_CLOEXEC) ? O_CLOEXEC : 0,
				};
				int r = ioctl(lfd, SECCOMP_IOCTL_NOTIF_ADDFD, &addfd);
				close(fd);
				if (r >= 0)
					continue; /* FLAG_SEND already answered the syscall */
				resp->error = -errno;
			}
		}
		ioctl(lfd, SECCOMP_IOCTL_NOTIF_SEND, resp);
	}
	free(req);
	free(resp);
}

static int run_t1(int n, const char *path)
{
	const char *root = getenv("BENCH_ROOT") ? getenv("BENCH_ROOT") : "/";
	int sv[2];

	if (socketpair(AF_UNIX, SOCK_STREAM, 0, sv) != 0)
		return 1;
	pid_t pid = fork();
	if (pid == 0) {
		close(sv[0]);
		int lfd = install_listener();
		if (lfd < 0) {
			fprintf(stderr, "install listener: %s\n", strerror(-lfd));
			_exit(3);
		}
		/* Hand the listener to the parent (SCM_RIGHTS), then run the workload. */
		char c = 0;
		struct iovec iov = { &c, 1 };
		char cbuf[CMSG_SPACE(sizeof(int))];
		struct msghdr msg = { .msg_iov = &iov, .msg_iovlen = 1, .msg_control = cbuf, .msg_controllen = sizeof(cbuf) };
		struct cmsghdr *cm = CMSG_FIRSTHDR(&msg);
		cm->cmsg_level = SOL_SOCKET;
		cm->cmsg_type = SCM_RIGHTS;
		cm->cmsg_len = CMSG_LEN(sizeof(int));
		memcpy(CMSG_DATA(cm), &lfd, sizeof(int));
		if (sendmsg(sv[1], &msg, 0) != 1)
			_exit(4);
		close(lfd);
		/* sendmsg is not filtered, so it cannot deadlock on the supervisor. */
		workload(n, path, "t1-user-notif");
		fflush(stdout);
		_exit(0);
	}
	close(sv[1]);
	char c;
	char cbuf[CMSG_SPACE(sizeof(int))];
	struct iovec iov = { &c, 1 };
	struct msghdr msg = { .msg_iov = &iov, .msg_iovlen = 1, .msg_control = cbuf, .msg_controllen = sizeof(cbuf) };
	if (recvmsg(sv[0], &msg, 0) != 1) {
		int st;
		waitpid(pid, &st, 0);
		fprintf(stderr, "child failed before handing over the listener (exit %d)\n", WEXITSTATUS(st));
		return 1;
	}
	int lfd;
	memcpy(&lfd, CMSG_DATA(CMSG_FIRSTHDR(&msg)), sizeof(int));
	/* Linux 6.6+: hand the CPU straight to the supervisor and back (no cross-CPU wakeups). */
	if (getenv("BENCH_SYNC") != NULL) {
		int r = ioctl(lfd, SECCOMP_IOCTL_NOTIF_SET_FLAGS, SECCOMP_USER_NOTIF_FD_SYNC_WAKE_UP, 0);
		fprintf(stderr, "sync wake-up: %s\n", r == 0 ? "on" : strerror(errno));
	}
	supervise(lfd, root);
	int st;
	waitpid(pid, &st, 0);
	return WIFEXITED(st) ? WEXITSTATUS(st) : 1;
}

/* Feature probe for the capability report / SPIKE-10 device run. */
static int probe(void)
{
	int sv[2];
	printf("{\"probe\":\"kernel_page_size\",\"value\":%ld}\n", sysconf(_SC_PAGESIZE));
	socketpair(AF_UNIX, SOCK_STREAM, 0, sv);
	pid_t pid = fork();
	if (pid == 0) {
		int lfd = install_listener();
		printf("{\"probe\":\"seccomp_new_listener\",\"ok\":%s,\"error\":\"%s\"}\n", lfd >= 0 ? "true" : "false",
		       lfd >= 0 ? "" : strerror(-lfd));
		fflush(stdout);
		_exit(lfd >= 0 ? 0 : 1);
	}
	int st;
	waitpid(pid, &st, 0);

	/* pidfd_open + pidfd_getfd on our own child (needs ptrace-read access). */
	pid = fork();
	if (pid == 0) {
		pause();
		_exit(0);
	}
	int pfd = (int) syscall(SYS_pidfd_open, pid, 0);
	int gfd = pfd >= 0 ? (int) syscall(SYS_pidfd_getfd, pfd, 1, 0) : -1;
	printf("{\"probe\":\"pidfd_getfd\",\"ok\":%s,\"error\":\"%s\"}\n", gfd >= 0 ? "true" : "false",
	       gfd >= 0 ? "" : strerror(errno));
	char buf[8] = { 0 };
	struct iovec l = { buf, 1 }, r = { buf, 1 };
	ssize_t pv = process_vm_readv(pid, &l, 1, &r, 1, 0);
	printf("{\"probe\":\"process_vm_readv\",\"ok\":%s,\"error\":\"%s\"}\n", pv == 1 ? "true" : "false",
	       pv == 1 ? "" : strerror(errno));
	kill(pid, SIGKILL);
	waitpid(pid, &st, 0);
	fflush(stdout);
	/* ADDFD with FLAG_SEND is exercised by "t1": run it with a small N. */
	{
		int lsv[2], ok = 0;
		socketpair(AF_UNIX, SOCK_STREAM, 0, lsv);
		pid = fork();
		if (pid == 0) {
			int lfd = install_listener();
			int r = lfd >= 0 ? ioctl(lfd, SECCOMP_IOCTL_NOTIF_SET_FLAGS, SECCOMP_USER_NOTIF_FD_SYNC_WAKE_UP, 0) : -1;
			printf("{\"probe\":\"user_notif_sync_wake_up\",\"ok\":%s,\"error\":\"%s\"}\n", r == 0 ? "true" : "false",
			       r == 0 ? "" : strerror(errno));
			fflush(stdout);
			_exit(0);
		}
		waitpid(pid, &st, 0);
		(void) ok;
	}
	return run_t1(200, "/proc/version") == 0 ? 0 : 1;
}

int main(int argc, char **argv)
{
	if (argc >= 2 && strcmp(argv[1], "probe") == 0)
		return probe();
	if (argc >= 4 && strcmp(argv[1], "native") == 0) {
		workload(atoi(argv[2]), argv[3], getenv("BENCH_LABEL") ? getenv("BENCH_LABEL") : "native");
		return 0;
	}
	if (argc >= 4 && strcmp(argv[1], "t1") == 0)
		return run_t1(atoi(argv[2]), argv[3]);
	fprintf(stderr, "usage: %s probe | native N PATH | t1 N PATH\n", argv[0]);
	return 2;
}
