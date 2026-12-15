/*
 * sigsys-probe: call every syscall the Android app filter blocks and check
 * that the process survives (proot must turn SIGSYS into an errno or an
 * emulation). Each call runs in its own forked child with zero arguments.
 * The child arms alarm(1); a call that blocks inside an emulation must be
 * interrupted by SIGALRM like a native call would be. If the parent has to
 * SIGKILL it after 3 s, the signal was deferred by the tracer: reported as
 * SIGNAL-DEFERRED (a correctness bug, counted separately from SIGSYS deaths).
 *
 * Exit status: 0 if no child died of SIGSYS (or any other unexpected signal).
 * With --expect-trap: 0 only if every child died of SIGSYS (filter self-test).
 *
 * Refuses to run unless a seccomp filter is active, so it never issues
 * privileged syscalls (reboot, sethostname, ...) for real.
 */
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#include "blocked.h"

static int seccomp_mode(void)
{
	char line[256];
	int mode = -1;
	FILE *f = fopen("/proc/self/status", "r");

	if (f == NULL)
		return -1;
	while (fgets(line, sizeof(line), f) != NULL)
		if (sscanf(line, "Seccomp: %d", &mode) == 1)
			break;
	fclose(f);
	return mode;
}

/* Calls that would fork or replace the process; not meaningful with zero args. */
static int skipped(const char *name)
{
	/* uretprobe (x86_64): kernels >= 6.12 exempt it from seccomp and raise SIGILL outside a probe. */
	static const char *const skip[] = { "fork", "vfork", "exit", "uretprobe", NULL };
	for (int i = 0; skip[i] != NULL; i++)
		if (strcmp(name, skip[i]) == 0)
			return 1;
	return 0;
}


static void on_alarm(int sig)
{
	(void) sig;
}

/*
 * Targeted check: a blocking accept(2) that the tracer re-issues as accept4(2)
 * after SIGSYS must still be interrupted by a signal (EINTR without SA_RESTART).
 * Returns 0 ok, 1 wrong result, 3 signal deferred, -1 not applicable.
 */
static int check_accept_interrupt(void)
{
	int nr = -1;
	for (int i = 0; i < BURROW_BLOCKED_COUNT; i++)
		if (strcmp(burrow_blocked_syscalls[i].name, "accept") == 0)
			nr = burrow_blocked_syscalls[i].nr;
	if (nr < 0)
		return -1;

	pid_t pid = fork();
	if (pid == 0) {
		struct sigaction sa = { .sa_handler = on_alarm };
		struct sockaddr_un addr = { .sun_family = AF_UNIX };
		int fd = socket(AF_UNIX, SOCK_STREAM, 0);
		snprintf(addr.sun_path, sizeof(addr.sun_path), "/tmp/burrow-probe-%d.sock", (int) getpid());
		unlink(addr.sun_path);
		if (fd < 0 || bind(fd, (struct sockaddr *) &addr, sizeof(addr)) != 0 || listen(fd, 1) != 0)
			_exit(1);
		sigaction(SIGALRM, &sa, NULL); /* no SA_RESTART */
		alarm(1);
		long r = syscall(nr, fd, 0, 0);
		int e = errno;
		unlink(addr.sun_path);
		_exit(r == -1 && e == EINTR ? 0 : 1);
	}
	int status, waited = 0;
	for (;;) {
		if (waitpid(pid, &status, WNOHANG) == pid)
			break;
		if (waited >= 3000) {
			kill(pid, SIGKILL);
			waitpid(pid, &status, 0);
			return 3;
		}
		nanosleep(&(struct timespec){ .tv_nsec = 10 * 1000 * 1000 }, NULL);
		waited += 10;
	}
	return (WIFEXITED(status) && WEXITSTATUS(status) == 0) ? 0 : 1;
}

int main(int argc, char **argv)
{
	int expect_trap = argc > 1 && strcmp(argv[1], "--expect-trap") == 0;
	int bad = 0, trapped = 0, handled = 0, timeouts = 0, skips = 0, deferred = 0;

	if (seccomp_mode() != 2) {
		fprintf(stderr, "sigsys-probe: no seccomp filter active; refusing to run\n");
		return 2;
	}

	for (int i = 0; i < BURROW_BLOCKED_COUNT; i++) {
		const struct burrow_blocked_syscall *s = &burrow_blocked_syscalls[i];
		int status;
		pid_t pid;

		if (skipped(s->name)) {
			printf("%-28s skipped\n", s->name);
			skips++;
			continue;
		}
		fflush(stdout);
		pid = fork();
		if (pid < 0) {
			perror("fork");
			return 1;
		}
		if (pid == 0) {
			long r;
			alarm(1);
			errno = 0;
			r = syscall(s->nr, 0, 0, 0, 0, 0, 0);
			printf("%-28s ret=%ld errno=%d (%s)\n", s->name, r, r < 0 ? errno : 0,
			       r < 0 ? strerror(errno) : "ok");
			fflush(stdout);
			_exit(0);
		}
		int waited = 0, killed = 0;
		for (;;) {
			pid_t w = waitpid(pid, &status, WNOHANG);
			if (w == pid)
				break;
			if (w < 0) {
				perror("waitpid");
				return 1;
			}
			if (waited >= 3000) {
				kill(pid, SIGKILL);
				killed = 1;
				waitpid(pid, &status, 0);
				break;
			}
			nanosleep(&(struct timespec){ .tv_nsec = 10 * 1000 * 1000 }, NULL);
			waited += 10;
		}
		if (killed) {
			printf("%-28s SIGNAL-DEFERRED (blocked in emulation, SIGALRM not delivered)\n", s->name);
			deferred++;
			continue;
		}
		if (WIFSIGNALED(status)) {
			int sig = WTERMSIG(status);
			if (sig == SIGALRM) {
				printf("%-28s blocked, interrupted by SIGALRM - handled\n", s->name);
				timeouts++;
			} else if (sig == SIGSYS) {
				printf("%-28s KILLED BY SIGSYS\n", s->name);
				trapped++;
			} else {
				printf("%-28s KILLED BY SIGNAL %d\n", s->name, sig);
				bad++;
			}
		} else {
			handled++;
		}
	}

	int acc = check_accept_interrupt();
	if (acc >= 0)
		printf("accept-interrupt check: %s\n", acc == 0 ? "ok (EINTR)" : acc == 3 ? "SIGNAL-DEFERRED" : "WRONG RESULT");
	if (acc == 3)
		deferred++;
	if (acc == 1)
		bad++;

	printf("\nsummary: %d blocked syscalls, %d handled, %d interrupted-by-SIGALRM, %d SIGNAL-DEFERRED, %d SIGSYS deaths, %d other deaths, %d skipped\n",
	       BURROW_BLOCKED_COUNT, handled, timeouts, deferred, trapped, bad, skips);
	if (expect_trap)
		return (trapped == BURROW_BLOCKED_COUNT - skips) ? 0 : 1;
	/* 0: all good; 1: SIGSYS/other deaths; 3: only SIGNAL-DEFERRED findings. */
	if (trapped != 0 || bad != 0)
		return 1;
	return deferred != 0 ? 3 : 0;
}
