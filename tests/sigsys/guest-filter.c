/*
 * A guest program with its own seccomp filter, as Firefox's and Chromium's sandboxes install:
 * getppid(2) traps with SECCOMP_RET_TRAP | 7 and the program's SIGSYS handler emulates it
 * (without SA_NODEFER, like Firefox's). Under proot and the Android-equivalent filter
 * (sigsys-sim), proot must deliver these SIGSYS to the program, not handle them as Android's
 * traps (patches/proot/0007). Between the traps the program creates a thread: glibc's new
 * thread calls set_robust_list(2), which Android traps, with every signal blocked, and the
 * kernel then resets the program's SIGSYS handler; proot must put it back (patches/proot/0008).
 * Exit 0 when the handler saw all three traps with their data.
 */
#include <linux/filter.h>
#include <linux/seccomp.h>
#include <pthread.h>
#include <signal.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/syscall.h>
#include <unistd.h>

#ifndef SYS_SECCOMP
#define SYS_SECCOMP 1
#endif

static volatile int handled, wrong;

static void *thread_main(void *arg)
{
	return arg;
}

static void on_sigsys(int sig, siginfo_t *si, void *ctx)
{
	(void)sig; (void)ctx;
	if (si->si_code == SYS_SECCOMP && si->si_errno == 7 && si->si_syscall == SYS_getppid)
		handled++;
	else
		wrong++;
	(void)syscall(SYS_getpid);   /* a syscall from the handler, allowed by both filters */
}

int main(void)
{
	struct sigaction sa;
	memset(&sa, 0, sizeof sa);
	sa.sa_sigaction = on_sigsys;
	sa.sa_flags = SA_SIGINFO;
	sigaction(SIGSYS, &sa, NULL);

	struct sock_filter f[] = {
		BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, nr)),
		BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, SYS_getppid, 0, 1),
		BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_TRAP | 7),
		BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW),
	};
	struct sock_fprog prog = { sizeof f / sizeof f[0], f };
	if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) || prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &prog)) {
		perror("guest-filter: seccomp");
		return 2;
	}
	for (int i = 0; i < 3; i++) {
		pthread_t thread;
		(void)syscall(SYS_getppid);
		if (pthread_create(&thread, NULL, thread_main, NULL) == 0)
			pthread_join(thread, NULL);
	}
	printf("guest-filter: %d of 3 traps reached the guest's handler, %d unexpected\n", handled, wrong);
	return handled == 3 && wrong == 0 ? 0 : 1;
}
