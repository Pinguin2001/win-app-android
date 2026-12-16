/*
 * burrow-segv: a crash reporter preloaded into one guest program while diagnosing a device
 * (debug builds only; M3 run 3, KWin's SIGSEGV on the Tab S9). On SIGSEGV, SIGBUS, SIGILL,
 * SIGFPE or SIGABRT it prints the fault address, the registers that matter and a backtrace as
 * "module+offset (symbol+offset)" to stderr, then re-raises the signal with the default action.
 * Offsets are what `addr2line`/`objdump` need with the same .deb's binaries and debug symbols.
 *
 *   LD_PRELOAD=/usr/local/lib/burrow-segv.so program ...
 *
 * Not async-signal-safe (dladdr, backtrace): acceptable for a process that is dying anyway.
 */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <execinfo.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <ucontext.h>
#include <unistd.h>

static void where(const char *what, uintptr_t addr)
{
	Dl_info info;
	if (addr != 0 && dladdr((void *) addr, &info) != 0 && info.dli_fname != NULL) {
		dprintf(2, "burrow-segv:   %s %#lx = %s+%#lx", what, (unsigned long) addr,
			info.dli_fname, (unsigned long) (addr - (uintptr_t) info.dli_fbase));
		if (info.dli_sname != NULL)
			dprintf(2, " (%s+%#lx)", info.dli_sname,
				(unsigned long) (addr - (uintptr_t) info.dli_saddr));
		dprintf(2, "\n");
	} else {
		dprintf(2, "burrow-segv:   %s %#lx (no module)\n", what, (unsigned long) addr);
	}
}

static void handler(int sig, siginfo_t *si, void *ctx)
{
	ucontext_t *uc = ctx;
	uintptr_t pc = 0, lr = 0, sp = 0, fp = 0;
#if defined(__aarch64__)
	pc = uc->uc_mcontext.pc;
	lr = uc->uc_mcontext.regs[30];
	fp = uc->uc_mcontext.regs[29];
	sp = uc->uc_mcontext.sp;
#elif defined(__x86_64__)
	pc = uc->uc_mcontext.gregs[REG_RIP];
	sp = uc->uc_mcontext.gregs[REG_RSP];
	fp = uc->uc_mcontext.gregs[REG_RBP];
#endif
	dprintf(2, "burrow-segv: pid %d got signal %d (%s), code %d, fault address %p\n",
		getpid(), sig, strsignal(sig), si->si_code, si->si_addr);
	where("pc", pc);
	where("lr", lr);
	dprintf(2, "burrow-segv:   sp %#lx fp %#lx\n", (unsigned long) sp, (unsigned long) fp);
#if defined(__aarch64__)
	for (int i = 0; i < 8; i++)
		dprintf(2, "burrow-segv:   x%d %#llx\n", i, (unsigned long long) uc->uc_mcontext.regs[i]);
#endif

	void *frames[48];
	int n = backtrace(frames, 48);
	dprintf(2, "burrow-segv: backtrace (%d frames):\n", n);
	for (int i = 0; i < n; i++) {
		char label[16];
		snprintf(label, sizeof(label), "#%d", i);
		where(label, (uintptr_t) frames[i]);
	}
	/* Frame-pointer chain as well: the unwinder can stop at code without unwind tables. */
	dprintf(2, "burrow-segv: frame-pointer chain:\n");
	for (int i = 0; i < 32 && fp != 0 && (fp & 7) == 0; i++) {
		uintptr_t *frame = (uintptr_t *) fp;
		uintptr_t ret = frame[1];
		if (ret == 0)
			break;
		char label[16];
		snprintf(label, sizeof(label), "fp#%d", i);
		where(label, ret);
		if (frame[0] <= fp)
			break;
		fp = frame[0];
	}
	signal(sig, SIG_DFL);
	raise(sig);
}

__attribute__((constructor)) static void install(void)
{
	static char altstack[64 * 1024];
	stack_t ss = { .ss_sp = altstack, .ss_size = sizeof(altstack) };
	sigaltstack(&ss, NULL);

	/* Load libgcc_s now, not inside the handler. */
	void *warm[2];
	backtrace(warm, 2);

	struct sigaction sa;
	memset(&sa, 0, sizeof(sa));
	sa.sa_sigaction = handler;
	sa.sa_flags = SA_SIGINFO | SA_ONSTACK | SA_RESETHAND;
	sigemptyset(&sa.sa_mask);
	int sigs[] = { SIGSEGV, SIGBUS, SIGILL, SIGFPE, SIGABRT };
	for (unsigned i = 0; i < sizeof(sigs) / sizeof(sigs[0]); i++)
		sigaction(sigs[i], &sa, NULL);
	/* Children (e.g. KWin's Xwayland) must not inherit it. */
	unsetenv("LD_PRELOAD");
}
