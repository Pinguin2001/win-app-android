/* Run argv with the signal mask a child of an Android app process inherits: ART blocks SIGPIPE,
 * SIGQUIT and SIGUSR1 in every thread (proot clears them, patches/proot/0004). */
#include <signal.h>
#include <stdio.h>
#include <unistd.h>

int main(int argc, char **argv)
{
	sigset_t set;

	if (argc < 2) {
		fprintf(stderr, "usage: %s PROGRAM [ARG...]\n", argv[0]);
		return 2;
	}
	sigemptyset(&set);
	sigaddset(&set, SIGPIPE);
	sigaddset(&set, SIGQUIT);
	sigaddset(&set, SIGUSR1);
	sigprocmask(SIG_BLOCK, &set, NULL);
	execv(argv[1], &argv[1]);
	perror("execv");
	return 127;
}
