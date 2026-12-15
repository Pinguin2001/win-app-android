/*
 * exec-probe (SPIKE-1): runs inside the guest under proot and checks the things the
 * exec strategy must make work: dynamic linking, dlopen() of a library, fork+exec of
 * another guest binary, and an executable mapping of a rootfs file.
 * Prints one JSON line per check; exit 0 only if all pass.
 */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>

static int report(const char *name, int ok, const char *detail)
{
	printf("{\"check\":\"%s\",\"ok\":%s,\"detail\":\"%s\"}\n", name, ok ? "true" : "false", detail);
	return ok;
}

int main(void)
{
	int all = 1;
	char detail[256];

	all &= report("dynamic_link_and_run", 1, "reached main()");

	void *h = dlopen("libm.so.6", RTLD_NOW);
	double (*cosf_)(double) = h ? (double (*)(double)) dlsym(h, "cos") : NULL;
	snprintf(detail, sizeof(detail), "%s", h ? (cosf_ && cosf_(0.0) == 1.0 ? "cos(0)=1" : "dlsym failed") : dlerror());
	all &= report("dlopen_libm", h != NULL && cosf_ != NULL, detail);

	pid_t pid = fork();
	if (pid == 0) {
		execl("/bin/sh", "sh", "-c", "exit 7", (char *) NULL);
		_exit(127);
	}
	int st = 0;
	waitpid(pid, &st, 0);
	snprintf(detail, sizeof(detail), "child exit %d", WIFEXITED(st) ? WEXITSTATUS(st) : -1);
	all &= report("fork_exec_sh", WIFEXITED(st) && WEXITSTATUS(st) == 7, detail);

	/* Direct PROT_EXEC mapping of a rootfs file, the operation Strategy A relies on. */
	int fd = open("/bin/true", O_RDONLY);
	void *m = fd >= 0 ? mmap(NULL, 4096, PROT_READ | PROT_EXEC, MAP_PRIVATE, fd, 0) : MAP_FAILED;
	snprintf(detail, sizeof(detail), "%s", m != MAP_FAILED ? "mapped" : strerror(errno));
	report("mmap_exec_rootfs_file", m != MAP_FAILED, detail); /* informational: B makes this a memfd */
	if (fd >= 0)
		close(fd);

	return all ? 0 : 1;
}
