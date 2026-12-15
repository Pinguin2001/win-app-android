/*
 * sigsys-probe: call every syscall the Android app filter blocks and check
 * that the process survives (proot must turn SIGSYS into an errno or an
 * emulation). Each call runs in its own forked child with zero arguments.
 * The child arms a 1 s ITIMER_REAL (setitimer, not alarm: alarm(2) is itself
 * blocked on x86_64 Android, so the timer would never fire under the simulator); a call that blocks inside an emulation must be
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
#include <sys/time.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#include "blocked.h"

/* A "Name:\t<hex>" line of /proc/self/status (SigBlk, SigIgn), or ~0 if missing. */
static unsigned long long status_hex(const char *name)
{
	char line[256];
	unsigned long long value = ~0ULL;
	size_t len = strlen(name);
	FILE *f = fopen("/proc/self/status", "r");

	if (f == NULL)
		return value;
	while (fgets(line, sizeof(line), f) != NULL)
		if (strncmp(line, name, len) == 0 && line[len] == ':' && sscanf(line + len + 1, "%llx", &value) == 1)
			break;
	fclose(f);
	return value;
}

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

/* SIGALRM after @ms milliseconds.  Not alarm(2): Android's x86_64 filter blocks it. */
static void arm_timer(long ms)
{
	struct itimerval it = { .it_value = { ms / 1000, (ms % 1000) * 1000 } };
	setitimer(ITIMER_REAL, &it, NULL);
}

static int blocked_nr(const char *name)
{
	for (int i = 0; i < BURROW_BLOCKED_COUNT; i++)
		if (strcmp(burrow_blocked_syscalls[i].name, name) == 0)
			return burrow_blocked_syscalls[i].nr;
	return -1;
}

/* Wait up to 3 s for @pid; returns 3 on timeout (killed), else 0 if it exited 0, else 1. */
static int wait_child(pid_t pid)
{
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

static int listen_unix(struct sockaddr_un *addr, const char *tag)
{
	int fd = socket(AF_UNIX, SOCK_STREAM, 0);
	addr->sun_family = AF_UNIX;
	snprintf(addr->sun_path, sizeof(addr->sun_path), "/tmp/burrow-probe-%s-%d.sock", tag, (int) getpid());
	unlink(addr->sun_path);
	if (fd < 0 || bind(fd, (struct sockaddr *) addr, sizeof(*addr)) != 0 || listen(fd, 1) != 0)
		return -1;
	return fd;
}

/*
 * Targeted check: a blocking accept(2) that the tracer re-issues as accept4(2)
 * after SIGSYS must still be interrupted by a signal (EINTR without SA_RESTART).
 * Returns 0 ok, 1 wrong result, 3 signal deferred, -1 not applicable.
 */
static int check_accept_interrupt(void)
{
	int nr = blocked_nr("accept");
	if (nr < 0)
		return -1;

	pid_t pid = fork();
	if (pid == 0) {
		struct sigaction sa = { .sa_handler = on_alarm };
		struct sockaddr_un addr;
		int fd = listen_unix(&addr, "eintr");
		if (fd < 0)
			_exit(1);
		sigaction(SIGALRM, &sa, NULL); /* no SA_RESTART */
		arm_timer(500);
		long r = syscall(nr, fd, 0, 0);
		int e = errno;
		unlink(addr.sun_path);
		_exit(r == -1 && e == EINTR ? 0 : 1);
	}
	return wait_child(pid);
}

/*
 * With SA_RESTART the kernel restarts the interrupted call.  The restart
 * re-executes the guest's original (trapped) accept, which the tracer must
 * emulate again; a client connecting after the signal must then be accepted.
 * Returns 0 ok, 1 wrong result, 3 hung, -1 not applicable.
 */
static int check_accept_restart(void)
{
	int nr = blocked_nr("accept");
	if (nr < 0)
		return -1;

	pid_t pid = fork();
	if (pid == 0) {
		struct sigaction sa = { .sa_handler = on_alarm, .sa_flags = SA_RESTART };
		struct sockaddr_un addr;
		int fd = listen_unix(&addr, "restart");
		if (fd < 0)
			_exit(1);
		sigaction(SIGALRM, &sa, NULL);
		if (fork() == 0) {
			nanosleep(&(struct timespec){ .tv_nsec = 800 * 1000 * 1000 }, NULL);
			int c = socket(AF_UNIX, SOCK_STREAM, 0);
			_exit(connect(c, (struct sockaddr *) &addr, sizeof(addr)) == 0 ? 0 : 1);
		}
		arm_timer(300);
		long r = syscall(nr, fd, 0, 0);
		unlink(addr.sun_path);
		_exit(r >= 0 ? 0 : 1);
	}
	return wait_child(pid);
}

static volatile sig_atomic_t race_seq, race_h1, race_h2;
static void race_on1(int sig) { (void) sig; race_h1 = ++race_seq; }
static void race_on2(int sig) { (void) sig; race_h2 = ++race_seq; }

/*
 * Signal race: SIGUSR1 is sent at a random point (0-200 us after a go byte)
 * around a blocking emulated accept; SIGUSR2 follows 50 ms later as a rescue.
 * Natively USR1's handler always runs before USR2's.  If the tracer catches
 * USR1 after rewriting the trapped syscall but before the replacement is
 * entered, it must deliver it then, not hold it back until the replacement
 * returns (here: until USR2).  Returns the number of held-back signals
 * (0 ok), or -1 when not applicable.
 */
static int check_signal_race(int iterations)
{
	int nr = blocked_nr("accept");
	if (nr < 0)
		return -1;

	pid_t pid = fork();
	if (pid != 0) {
		int status;
		waitpid(pid, &status, 0);
		return WIFEXITED(status) ? WEXITSTATUS(status) : iterations;
	}

	struct sigaction a1 = { .sa_handler = race_on1 }, a2 = { .sa_handler = race_on2 };
	struct sockaddr_un addr;
	int fd = listen_unix(&addr, "race"), go[2], ack[2], held = 0;
	pid_t self = getpid();
	if (fd < 0 || pipe(go) != 0 || pipe(ack) != 0)
		_exit(iterations);
	sigaction(SIGUSR1, &a1, NULL);
	sigaction(SIGUSR2, &a2, NULL);
	pid_t sender = fork();
	if (sender == 0) {
		unsigned char d;
		while (read(go[0], &d, 1) == 1) {
			struct timespec t0, t;
			clock_gettime(CLOCK_MONOTONIC, &t0);
			do
				clock_gettime(CLOCK_MONOTONIC, &t);
			while ((t.tv_sec - t0.tv_sec) * 1000000000L + (t.tv_nsec - t0.tv_nsec) < d * 1000L);
			kill(self, SIGUSR1);
			nanosleep(&(struct timespec){ .tv_nsec = 50 * 1000 * 1000 }, NULL);
			kill(self, SIGUSR2);
			if (write(ack[1], &d, 1) != 1)
				_exit(1);
		}
		_exit(0);
	}
	srand(1);
	for (int i = 0; i < iterations; i++) {
		unsigned char d = rand() % 200, x;
		race_seq = race_h1 = race_h2 = 0;
		if (write(go[1], &d, 1) != 1)
			break;
		syscall(nr, fd, 0, 0);
		while (read(ack[0], &x, 1) != 1)
			;
		for (int j = 0; j < 100 && !(race_h1 && race_h2); j++)
			nanosleep(&(struct timespec){ .tv_nsec = 2 * 1000 * 1000 }, NULL);
		if (race_h2 && (!race_h1 || race_h1 > race_h2))
			held++;
	}
	kill(sender, SIGKILL);
	waitpid(sender, NULL, 0);
	unlink(addr.sun_path);
	_exit(held > 255 ? 255 : held);
}

int main(int argc, char **argv)
{
	int expect_trap = argc > 1 && strcmp(argv[1], "--expect-trap") == 0;
	int bad = 0, trapped = 0, handled = 0, timeouts = 0, skips = 0, deferred = 0;

	if (seccomp_mode() != 2) {
		fprintf(stderr, "sigsys-probe: no seccomp filter active; refusing to run\n");
		return 2;
	}

	/* A guest must start with no blocked signal: an Android app process blocks some in all
	 * its threads and its children inherit them (proot clears them, patches/proot/0004). */
	unsigned long long blk = status_hex("SigBlk"), ign = status_hex("SigIgn");
	printf("signal state at start: SigBlk=%016llx SigIgn=%016llx\n", blk, ign);
	if (blk != 0) {
		printf("INHERITED-SIGNAL-MASK: these signals never reach the guest (SIGNAL-DEFERRED)\n");
		deferred++;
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
			arm_timer(1000);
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
	int rst = check_accept_restart();
	if (rst >= 0)
		printf("accept-restart check (SA_RESTART): %s\n", rst == 0 ? "ok (restarted, accepted)" : rst == 3 ? "HUNG" : "WRONG RESULT");
	if (rst == 3)
		deferred++;
	if (rst == 1)
		bad++;
	int race = check_signal_race(200);
	if (race >= 0)
		printf("signal-race check (200 runs): %s (%d held back)\n", race == 0 ? "ok" : "SIGNAL-DEFERRED", race);
	if (race > 0)
		deferred++;

	printf("\nsummary: %d blocked syscalls, %d handled, %d interrupted-by-SIGALRM, %d SIGNAL-DEFERRED, %d SIGSYS deaths, %d other deaths, %d skipped\n",
	       BURROW_BLOCKED_COUNT, handled, timeouts, deferred, trapped, bad, skips);
	if (expect_trap)
		return (trapped == BURROW_BLOCKED_COUNT - skips) ? 0 : 1;
	/* 0: all good; 1: SIGSYS/other deaths; 3: only SIGNAL-DEFERRED findings. */
	if (trapped != 0 || bad != 0)
		return 1;
	return deferred != 0 ? 3 : 0;
}
