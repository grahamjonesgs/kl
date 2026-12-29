/*
 * klrt: the Kl runtime, linked into every Kl program by klc.
 *
 * Small and libc-based. Generated code calls these functions with i64 and
 * pointer arguments only, so the C ABI's sign/zero extension rules for
 * narrower integers never come into play (on any target).
 *
 * Built with -DKL_LEAK_CHECK (klc --leak-check), it counts the heap blocks
 * the program allocates and frees and reports the difference at exit.
 *
 * Built with -DKL_CHECKED (klc --checked, which implies the leak check), the
 * heap is the checked allocator below ("checked builds"): every block is
 * registered, freed blocks are kept (poisoned) rather than reused, and the
 * generated code checks each access through a pointer or a view.
 *
 * Device registers (K4): on bare metal (-DKL_BAREMETAL) klc's code accesses
 * them itself. Hosted, it calls kl_mmio_read / kl_mmio_write here, built
 * either for the board's Linux (-DKL_MMIO_LINUX: /dev/klausscpu-mmio) or as
 * a mock for tests on the PC (-DKL_MMIO_MOCK: a register file in memory).
 * `wait change` calls kl_mmio_wait on every target (bare metal included).
 */
#include <inttypes.h>
#ifdef __APPLE__
#include <stdarg.h>
#endif
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#ifndef KL_BAREMETAL
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <sys/time.h>
#include <time.h>
#include <unistd.h>
#ifdef KL_PROCESS
#include <dirent.h>
#include <limits.h>
#include <poll.h>
#include <spawn.h>
#include <sys/select.h>
#include <sys/stat.h>
#include <sys/wait.h>
#endif
#endif

#ifndef KL_BAREMETAL
/*
 * ---- the host system ----------------------------------------------------
 *
 * Kl's numbers for errors and signals are Linux's on every system: lib/
 * and Kl programs compare with them, and os.Error shows them. errno_linux
 * and sig_linux turn the C library's numbers into those on their way to
 * Kl, errno_host and sig_host turn them back; within this file they are
 * the C library's. HOST_CLOCK is the clock that only goes forward and
 * stands still while the machine sleeps.
 */
#ifndef __APPLE__
#define HOST_CLOCK CLOCK_MONOTONIC
#define errno_linux(e) (e)
#define errno_host(e) (e)
#define sig_linux(s) (s)
#define sig_host(s) (s)
#else
#include <mach-o/dyld.h>
#include <sys/event.h>

/* (macOS's CLOCK_MONOTONIC goes on while the machine sleeps, and has steps
 * of 1 us.) */
#define HOST_CLOCK CLOCK_UPTIME_RAW

/* The errors whose numbers differ; 1 to 34 are the same but for 11. Where
 * two of macOS's have one Linux number, the first is what goes back. */
static const struct {
	int16_t lin;
	int16_t mac;
} errno_map[] = {
	{ 11, EAGAIN },	     { 35, EDEADLK },	    { 36, ENAMETOOLONG },  { 37, ENOLCK },
	{ 38, ENOSYS },	     { 39, ENOTEMPTY },	    { 40, ELOOP },	   { 42, ENOMSG },
	{ 43, EIDRM },	     { 60, ENOSTR },	    { 61, ENODATA },	   { 62, ETIME },
	{ 63, ENOSR },	     { 66, EREMOTE },	    { 67, ENOLINK },	   { 71, EPROTO },
	{ 72, EMULTIHOP },   { 74, EBADMSG },	    { 75, EOVERFLOW },	   { 84, EILSEQ },
	{ 87, EUSERS },	     { 88, ENOTSOCK },	    { 89, EDESTADDRREQ },  { 90, EMSGSIZE },
	{ 91, EPROTOTYPE },  { 92, ENOPROTOOPT },   { 93, EPROTONOSUPPORT }, { 94, ESOCKTNOSUPPORT },
	{ 95, ENOTSUP },     { 95, EOPNOTSUPP },    { 96, EPFNOSUPPORT },  { 97, EAFNOSUPPORT },
	{ 98, EADDRINUSE },  { 99, EADDRNOTAVAIL }, { 100, ENETDOWN },	   { 101, ENETUNREACH },
	{ 102, ENETRESET },  { 103, ECONNABORTED }, { 104, ECONNRESET },   { 105, ENOBUFS },
	{ 106, EISCONN },    { 107, ENOTCONN },	    { 108, ESHUTDOWN },	   { 109, ETOOMANYREFS },
	{ 110, ETIMEDOUT },  { 111, ECONNREFUSED }, { 112, EHOSTDOWN },	   { 113, EHOSTUNREACH },
	{ 114, EALREADY },   { 115, EINPROGRESS },  { 116, ESTALE },	   { 122, EDQUOT },
	{ 125, ECANCELED },  { 130, EOWNERDEAD },   { 131, ENOTRECOVERABLE },
};
#define ERRNO_MAP_LEN (sizeof errno_map / sizeof errno_map[0])

/* An error Linux doesn't have is 1000 and macOS's number. */
static int errno_linux(int e)
{
	for (size_t i = 0; i < ERRNO_MAP_LEN; i++)
		if (errno_map[i].mac == e)
			return errno_map[i].lin;
	return e <= 34 ? e : 1000 + e;
}

/* -1 for a number macOS has no error for. */
static int errno_host(int64_t e)
{
	for (size_t i = 0; i < ERRNO_MAP_LEN; i++)
		if (errno_map[i].lin == e)
			return errno_map[i].mac;
	if (e <= 34)
		return (int)e;
	return e > 1000 && e <= 1000 + ELAST ? (int)(e - 1000) : -1;
}

#ifdef KL_PROCESS
static const struct {
	int8_t lin;
	int8_t mac;
} sig_map[] = {
	{ 7, SIGBUS },	 { 10, SIGUSR1 }, { 12, SIGUSR2 }, { 17, SIGCHLD }, { 18, SIGCONT }, { 19, SIGSTOP },
	{ 20, SIGTSTP }, { 23, SIGURG },  { 29, SIGIO },   { 31, SIGSYS },
	/* Linux has no such signals: numbers past its last, 64. */
	{ 71, SIGEMT },	 { 93, SIGINFO },
};
#define SIG_MAP_LEN (sizeof sig_map / sizeof sig_map[0])

static int sig_linux(int s)
{
	for (size_t i = 0; i < SIG_MAP_LEN; i++)
		if (sig_map[i].mac == s)
			return sig_map[i].lin;
	return s;
}

/* -1 (which `kill` refuses with EINVAL) for a signal macOS doesn't have. */
static int sig_host(int64_t s)
{
	for (size_t i = 0; i < SIG_MAP_LEN; i++)
		if (sig_map[i].lin == s)
			return sig_map[i].mac;
	for (size_t i = 0; i < SIG_MAP_LEN; i++)
		if (sig_map[i].mac == s)
			return -1;
	return s >= 0 && s < NSIG ? (int)s : -1;
}
#endif

/* glibc's and musl's errno, for a Kl program that declares it (klk's own
 * modules do): a copy with Linux's number as of this call, to be read at
 * once; neither writing it nor keeping the pointer reaches errno. */
int *__errno_location(void)
{
	static _Thread_local int copy;
	copy = errno_linux(errno);
	return &copy;
}

#ifdef KL_PROCESS
/* Linux's prctl, of which macOS needs one part: PR_SET_PDEATHSIG (1), the
 * signal this process gets when its parent ends (klk's klc-tools asks for
 * SIGKILL). A thread, started once, waits for that end. Weak, so that a
 * program may have a `prctl` of its own. */
static _Atomic int parent_signal;

static void *parent_watch(void *p)
{
	int kq = (int)(intptr_t)p;
	struct kevent ev;
	int n;
	do
		n = kevent(kq, NULL, 0, &ev, 1, NULL);
	while (n < 0 && errno == EINTR);
	int sig = parent_signal;
	if (n > 0 && sig)
		kill(getpid(), sig);
	close(kq);
	return NULL;
}

__attribute__((weak)) int prctl(int option, ...)
{
	static _Atomic int watching;
	va_list ap;
	va_start(ap, option);
	unsigned long arg = va_arg(ap, unsigned long);
	va_end(ap);
	int sig = arg <= 64 ? sig_host((int64_t)arg) : -1;
	if (option != 1 || sig < 0) {
		errno = EINVAL;
		return -1;
	}
	parent_signal = sig;
	if (!sig || watching)
		return 0;
	int kq = kqueue();
	if (kq < 0)
		return -1;
	fcntl(kq, F_SETFD, FD_CLOEXEC);
	struct kevent ev;
	EV_SET(&ev, (uintptr_t)getppid(), EVFILT_PROC, EV_ADD | EV_ONESHOT, NOTE_EXIT, 0, NULL);
	if (kevent(kq, &ev, 1, NULL, 0, NULL) < 0) {
		int e = errno;
		close(kq);
		if (e == ESRCH) /* it has just ended */
			return kill(getpid(), sig);
		errno = e;
		return -1;
	}
	/* The thread takes no signals: they are for the program's threads. */
	sigset_t all, old;
	sigfillset(&all);
	pthread_sigmask(SIG_SETMASK, &all, &old);
	pthread_t t;
	int rc = pthread_create(&t, NULL, parent_watch, (void *)(intptr_t)kq);
	pthread_sigmask(SIG_SETMASK, &old, NULL);
	if (rc) {
		close(kq);
		errno = rc;
		return -1;
	}
	pthread_detach(t);
	watching = 1;
	return 0;
}
#endif
#endif
#endif

/* Where a panic happened: a constant emitted by klc for each check site. */
struct kl_loc {
	const char *file;
	int64_t file_len;
	int64_t line;
	int64_t col;
};

/*
 * ---- output ------------------------------------------------------------
 *
 * Everything the runtime prints goes through out() (fd 1 for print, 2 for
 * panics and reports), with its own number formatting, so that it is safe
 * where a handler runs (K5):
 * - bare metal: straight to the UART, each byte sent with interrupts off
 *   between the TX_BUSY test and the TX_DATA store (an interrupt handler
 *   that prints between the two would make the store land while the
 *   transmitter is busy, and the byte would be lost); a '\n' goes out as
 *   CR LF, as the runtime's uart_putc does;
 * - hosted, once an `every` timer runs (kl_signals): write(2), which is
 *   async-signal-safe, unbuffered, so the main program's and the signal
 *   handler's output come out in the order they were printed;
 * - hosted otherwise: stdio, buffered as before.
 */
#ifdef KL_BAREMETAL
#define UART_TX (*(volatile uint64_t *)0xF0010000u)
#define UART_STATUS (*(volatile uint64_t *)0xF0010010u)
#define UART_TX_BUSY 1u

static void uart_byte(uint8_t c)
{
	for (;;) {
		unsigned on = __builtin_klausscpu_di();
		if (!(UART_STATUS & UART_TX_BUSY)) {
			UART_TX = c;
			__builtin_klausscpu_ei(on);
			return;
		}
		__builtin_klausscpu_ei(on);
	}
}

static void out(int fd, const char *p, int64_t n)
{
	(void)fd;
	for (int64_t i = 0; i < n; i++) {
		if (p[i] == '\n')
			uart_byte('\r');
		uart_byte((uint8_t)p[i]);
	}
}

static void flush_stdout(void)
{
}
#else
/* An `every` timer is running: SIGALRM may arrive at any time. */
static volatile sig_atomic_t kl_signals;
/* Running the `every` body (in the signal handler). */
static volatile sig_atomic_t kl_in_handler;

#ifdef KL_MMIO_MOCK
static void mock_stdout(const char *p, int64_t n);
#endif

static void out(int fd, const char *p, int64_t n)
{
#ifdef KL_MMIO_MOCK
	/* On bare metal standard output is the UART's: its time (milestone
	 * H review). */
	if (fd == 1)
		mock_stdout(p, n);
#endif
	if (!kl_signals) {
		if (fd == 2)
			fflush(stdout);
		fwrite(p, 1, (size_t)n, fd == 1 ? stdout : stderr);
		return;
	}
	while (n > 0) {
		ssize_t w = write(fd, p, (size_t)n);
		if (w < 0) {
			if (errno == EINTR)
				continue;
			return;
		}
		p += w;
		n -= w;
	}
}

static void flush_stdout(void)
{
	if (!kl_signals)
		fflush(stdout);
}
#endif

static void out_str(int fd, const char *s)
{
	out(fd, s, (int64_t)strlen(s));
}

static int fmt_u64(char *buf, uint64_t v)
{
	char t[20];
	int n = 0;
	do {
		t[n++] = (char)('0' + v % 10);
		v /= 10;
	} while (v);
	for (int i = 0; i < n; i++)
		buf[i] = t[n - 1 - i];
	return n;
}

static int fmt_i64(char *buf, int64_t v)
{
	if (v < 0) {
		buf[0] = '-';
		return 1 + fmt_u64(buf + 1, 0 - (uint64_t)v);
	}
	return fmt_u64(buf, (uint64_t)v);
}

/* "0x" and lower-case hex digits, as printf's 0x%llx. */
static int fmt_hex(char *buf, uint64_t v)
{
	char t[16];
	int n = 0;
	do {
		t[n++] = "0123456789abcdef"[v & 15];
		v >>= 4;
	} while (v);
	buf[0] = '0';
	buf[1] = 'x';
	for (int i = 0; i < n; i++)
		buf[2 + i] = t[n - 1 - i];
	return 2 + n;
}

static void out_u64(int fd, uint64_t v)
{
	char b[24];
	out(fd, b, fmt_u64(b, v));
}

static void out_i64(int fd, int64_t v)
{
	char b[24];
	out(fd, b, fmt_i64(b, v));
}

/* A value printed signed or unsigned, as its Kl type was. */
static void out_int(int fd, int64_t v, int64_t is_signed)
{
	if (is_signed)
		out_i64(fd, v);
	else
		out_u64(fd, (uint64_t)v);
}

void kl_print_str(const char *p, int64_t len)
{
	out(1, p, len);
}

void kl_print_i64(int64_t v)
{
	out_i64(1, v);
}

void kl_print_u64(uint64_t v)
{
	out_u64(1, v);
}

void kl_print_bool(int64_t b)
{
	out_str(1, b ? "true" : "false");
}

/* `os.eprint` (milestone S): as `print`, to stderr. out() flushes what
 * `print` buffered first, so the two keep their order in one file. */
void kl_eprint_str(const char *p, int64_t len)
{
	out(2, p, len);
}

void kl_eprint_i64(int64_t v)
{
	out_i64(2, v);
}

void kl_eprint_u64(uint64_t v)
{
	out_u64(2, v);
}

void kl_eprint_bool(int64_t b)
{
	out_str(2, b ? "true" : "false");
}

/* The test program of `klc test` (milestone P) is running a test: a panic's
 * head starts with a \001 byte, so that klc test tells the runtime's panic
 * from text the test printed (its review, n2). */
static int kl_test_mode;

/* "panic at file:line:col: " on stderr, after what was printed. */
/* A panic is being printed (milestone W): a panic inside a `fmt` called
   to print a panic's values starts on a line of its own, then exits. */
static int panicking;

/* How many of the program's own `fmt`s are running (milestone W's review,
   tools R2): klc's code calls kl_fmt_enter before one and kl_fmt_leave
   after it. Only a panic inside one starts on a new line; any other
   nested panic (a checked build's, in klc's own printing code) continues
   the line, as before W. */
static int fmt_depth;

void kl_fmt_enter(void)
{
	fmt_depth++;
}

void kl_fmt_leave(void)
{
	fmt_depth--;
}

static void panic_head(const struct kl_loc *loc)
{
	if (panicking && fmt_depth > 0)
		out_str(2, "\n");
	panicking = 1;
	flush_stdout();
	if (kl_test_mode)
		out_str(2, "\001");
	out_str(2, "panic at ");
	out(2, loc->file, loc->file_len);
	out_str(2, ":");
	out_i64(2, loc->line);
	out_str(2, ":");
	out_i64(2, loc->col);
	out_str(2, ": ");
}

_Noreturn static void kl_exit(int code);

/* Panics exit with status 101, as Rust programs do. */
#ifdef KL_TASKS
static void task_note(void);
#endif

_Noreturn static void panic_exit(void)
{
#ifdef KL_TASKS
	task_note();
#endif
	kl_exit(101);
}

/* A panic that prints values (milestone P: `assert_eq`, `unwrap` of an
 * `Err`): its head, then klc's code prints the values to stderr, then the
 * end. */
void kl_panic_begin(const struct kl_loc *loc)
{
	panic_head(loc);
}

_Noreturn void kl_panic_end(void)
{
	out_str(2, "\n");
	panic_exit();
}

_Noreturn void kl_panic(const char *msg, int64_t len, const struct kl_loc *loc)
{
	panic_head(loc);
	out(2, msg, len);
	out_str(2, "\n");
	panic_exit();
}

_Noreturn void kl_panic_bounds(int64_t index, int64_t len, int64_t index_signed,
			       const struct kl_loc *loc)
{
	panic_head(loc);
	out_str(2, "index out of bounds: the len is ");
	out_i64(2, len);
	out_str(2, " but the index is ");
	out_int(2, index, index_signed);
	out_str(2, "\n");
	panic_exit();
}

/* signed_flags: bit 0 when lo has a signed type, bit 1 when hi has; bit 2
 * when hi is an inclusive end (`a[lo..=hi]`, which needs lo <= hi + 1 and
 * hi < len). */
_Noreturn void kl_panic_slice(int64_t lo, int64_t hi, int64_t len,
			      int64_t signed_flags, const struct kl_loc *loc)
{
	panic_head(loc);
	if (signed_flags & 4) {
		if ((uint64_t)lo > (uint64_t)hi + 1) {
			out_str(2, "slice index starts at ");
			out_int(2, lo, signed_flags & 1);
			out_str(2, " but the inclusive range ends at ");
			out_int(2, hi, signed_flags & 2);
		} else {
			out_str(2, "inclusive range end index ");
			out_int(2, hi, signed_flags & 2);
			out_str(2, " out of range for slice of length ");
			out_i64(2, len);
		}
	} else if ((uint64_t)lo > (uint64_t)hi) {
		out_str(2, "slice index starts at ");
		out_int(2, lo, signed_flags & 1);
		out_str(2, " but ends at ");
		out_int(2, hi, signed_flags & 2);
	} else {
		out_str(2, "range end index ");
		out_int(2, hi, signed_flags & 2);
		out_str(2, " out of range for slice of length ");
		out_i64(2, len);
	}
	out_str(2, "\n");
	panic_exit();
}

_Noreturn void kl_panic_null(const struct kl_loc *loc)
{
	panic_head(loc);
	out_str(2, "null pointer dereference\n");
	panic_exit();
}

_Noreturn void kl_panic_call_null(const struct kl_loc *loc)
{
	panic_head(loc);
	out_str(2, "call of a null function value\n");
	panic_exit();
}

/* A match found a tag that is no variant's (only zeroed memory, from
 * alloc, can hold one). */
_Noreturn void kl_panic_tag(int64_t tag, int64_t tag_signed, const char *name,
			    int64_t name_len, const struct kl_loc *loc)
{
	panic_head(loc);
	out_str(2, "enum `");
	out(2, name, name_len);
	out_str(2, "` has no variant with the value ");
	out_int(2, tag, tag_signed);
	out_str(2, "\n");
	panic_exit();
}

/*
 * ---- interrupts and `every` (K5) -------------------------------------------
 *
 * kl_irq_disable() turns interrupts off and says whether they were on;
 * kl_irq_restore(on) turns them back on if they were (`critical`, and the
 * test of a `wait until` on shared variables). kl_irq_wait(on), called
 * with them off, sleeps until an interrupt is pending; the restore that
 * follows takes it.
 * - Bare metal: the CPU's DI / EI (DI returns the old enable bit, EI sets
 *   it) and WAIT, which wakes on a pending interrupt even while they are
 *   off, without taking it (CPU_ARCHITECTURE.md §12, §13.1).
 * - Hosted: the `every` timer's SIGALRM is blocked and unblocked with
 *   sigprocmask, and sigsuspend waits; without an `every` there is nothing
 *   to turn off (the calls do nothing). Both act on the calling thread,
 *   the program's own, where every_signal runs the handlers.
 */
#ifdef KL_TASKS
/* How many `critical`s (kl_irq_disable without its kl_irq_restore) the
 * running code is in: a task gives way in none. */
static volatile int irq_depth;
#define IRQ_DEPTH(n) (irq_depth += (n))
static int64_t task_deadline(int64_t t, int64_t t_signed, int64_t scale);
static int64_t task_wait_until(int64_t until);
static int64_t task_poll_over(int64_t until);
#else
#define IRQ_DEPTH(n) ((void)0)
#endif

#ifdef KL_BAREMETAL
int64_t kl_irq_disable(void)
{
	int64_t on = __builtin_klausscpu_di();
	IRQ_DEPTH(1);
	return on;
}

void kl_irq_restore(int64_t on)
{
	IRQ_DEPTH(-1);
	__builtin_klausscpu_ei(on);
}

void kl_irq_wait(int64_t on)
{
	/* Interrupts were already off (the code runs in a handler, or in a
	 * critical section): no handler can run, so don't sleep. */
	if (on)
		__asm__ volatile("wait" ::: "memory");
}

/* `wait QUEUE within T` (lib/queue.kl). kl_irq_deadline gives the moment T
 * (`scale` ms each) from now, INT64_MAX for never. kl_irq_wait_until, called
 * with interrupts off, gives 0 when it has come; else it sleeps until an
 * interrupt or that moment, or returns early, and gives 1: the caller looks
 * again.
 * - Bare metal: CLOCK_MS. WAIT has no timeout, so it is used only while the
 *   timer is sure to interrupt before the moment; the last tick is polled,
 *   and so is all of it when the timer is masked.
 * - Hosted: HOST_CLOCK in ns, and pselect, which lets SIGALRM in and sleeps
 *   in one step. */
#define BM_CLOCK_MS (*(volatile uint64_t *)0xF00F0040u)
#define BM_INT_MASK (*(volatile uint64_t *)0xF00F0000u)
#define BM_INT_VEC0 (*(volatile uint64_t *)0xF00F0010u)
#define BM_TIMER_PERIOD (*(volatile uint64_t *)0xF00F0030u)
#define BM_TIMER_COUNT (*(volatile uint64_t *)0xF00F0038u)

int64_t kl_irq_deadline(int64_t t, int64_t t_signed, int64_t scale)
{
#ifdef KL_TASKS
	return task_deadline(t, t_signed, scale);
#endif
	if (t_signed && t < 0)
		t = 0;
	uint64_t now = BM_CLOCK_MS;
	if ((uint64_t)t > (INT64_MAX - now) / (uint64_t)scale)
		return INT64_MAX;
	return (int64_t)(now + (uint64_t)t * (uint64_t)scale);
}

/* Before an `every` program's timer is started, its period just written: a
 * tick that came due during the start-up (the timer runs from reset) is let
 * go, or the first one would come before `main`, and each a period early.
 * Only an interrupt taken clears INT_PENDING's bit: one with a handler that
 * does nothing. (The next tick is a period away. It is taken within a few
 * instructions; but not while a debugger steps by instructions, or with
 * interrupts off: then it stays, and the program goes on.) */
void kl_irq_no_tick(void);
__asm__("	.text\n	.p2align 3\n	.type kl_irq_no_tick, @function\nkl_irq_no_tick:\n	iret\n"
	"	.size kl_irq_no_tick, .-kl_irq_no_tick\n");
#define BM_INT_PENDING (*(volatile uint64_t *)0xF00F0008u)
void kl_every_fresh(void)
{
	BM_INT_VEC0 = (uint64_t)(uintptr_t)kl_irq_no_tick;
	BM_INT_MASK |= 1;
	for (int i = 0; i < 100 && (BM_INT_PENDING & 1); i++)
		;
	BM_INT_MASK &= ~(uint64_t)1;
}

int64_t kl_irq_wait_until(int64_t until)
{
#ifdef KL_TASKS
	return task_wait_until(until);
#endif
	int64_t left = until - (int64_t)BM_CLOCK_MS;
	if (left <= 0)
		return 0;
	/* (A source without a handler, its vector 0, doesn't end a WAIT.) */
	if ((BM_INT_MASK & 1) && BM_INT_VEC0) {
		/* (The clock's millisecond may be nearly over: one less.) */
		uint64_t period = BM_TIMER_PERIOD, count = BM_TIMER_COUNT;
		uint64_t tick = count < period ? period - count : 0;
		if ((int64_t)(tick / 100000) + 2 <= left)
			__asm__ volatile("wait" ::: "memory");
	}
	return 1;
}

/* The clock of a program's waits (`wait N ms`): nanoseconds, which only grow.
 * kl_clock_sleep(until), called with interrupts off, sleeps until that moment
 * or an interrupt, and may return early: the caller turns interrupts back on
 * (so that the handler runs) and looks again. INT64_MAX: only an interrupt ends
 * it, so one must be able to come.
 * - Bare metal: the cycle counter (100 MHz), as CLOCK_MS could end a wait a
 *   millisecond early. DELAY when no interrupt source is on; WAIT, which has no
 *   timeout, only while the timer is sure to come before the moment; else it
 *   returns, and the caller watches the clock.
 * - Hosted: HOST_CLOCK, and pselect, which lets SIGALRM in and sleeps in one
 *   step. */
#define BM_CYCLE_NS 10
int64_t kl_clock_now(void)
{
	uint64_t c;
	__asm__ volatile("mfsr %0, 8" : "=r"(c)::"memory");
	return (int64_t)(c * BM_CYCLE_NS);
}

void kl_clock_sleep(int64_t until)
{
	int64_t left = (until - kl_clock_now()) / BM_CYCLE_NS;
	if (left <= 0)
		return;
	uint64_t mask = BM_INT_MASK;
	if (!mask) {
		/* DELAY's unit is 8192 cycles, its operand 32 bits. */
		uint64_t units = (uint64_t)left >> 13;
		if (units > UINT32_MAX)
			units = UINT32_MAX;
		if (units)
			__asm__ volatile("delayr %0" ::"r"(units) : "memory");
		return;
	}
	if (until != INT64_MAX) {
		if (!(mask & 1) || !BM_INT_VEC0)
			return;
		uint64_t period = BM_TIMER_PERIOD, count = BM_TIMER_COUNT;
		int64_t tick = count < period ? (int64_t)(period - count) : 0;
		if (tick + 100 > left)
			return;
	}
	__asm__ volatile("wait" ::: "memory");
}

/* `wait REG within T` (lib/ready.kl) looks again and again: the end T, and is
 * it over? Bare metal: CYCLE, 100 a microsecond (CLOCK_MS may be nearly at
 * its next millisecond, so that a wait by it ends early). */
static uint64_t cycle_now(void)
{
	uint64_t c;
	__asm__ volatile("mfsr %0, 8" : "=r"(c));
	return c;
}

int64_t kl_irq_poll_end(int64_t t, int64_t t_signed, int64_t scale)
{
#ifdef KL_TASKS
	return task_deadline(t, t_signed, scale);
#endif
	if (t_signed && t < 0)
		t = 0;
	uint64_t now = cycle_now(), unit = (uint64_t)scale * 100000;
	if ((uint64_t)t > (INT64_MAX - now) / unit)
		return INT64_MAX;
	return (int64_t)(now + (uint64_t)t * unit);
}

int64_t kl_irq_poll_over(int64_t until)
{
#ifdef KL_TASKS
	return task_poll_over(until);
#endif
	return (int64_t)cycle_now() >= until;
}
#else
static int64_t mono_ns(void);
#ifdef KL_MOCK_TEST
/* A test on mock time (`mt_on`): the mock's clock runs the handlers and the
 * waits, and no signal does ("a test's clock" at the end of this file). */
static int mt_on, mt_stuck;
static int64_t mt_irq_disable(void);
static void mt_irq_restore(int64_t on);
static void mt_irq_wait(uint64_t until);
static int64_t mt_deadline(int64_t t, int64_t scale);
static int64_t mt_irq_wait_until(int64_t until);
static int64_t mt_clock_now(void);
static void mt_clock_sleep(int64_t until);
static int mt_past(int64_t until);
static void mt_every(int64_t n, const int64_t *ms, void (*const *bodies)(void));
static int mt_watching(void);
void kl_mock_poll(void);
#ifdef KL_TASKS
static void mt_live(const char *what);
static int64_t mt_handler_n;
#endif
#endif
static void alarm_set(sigset_t *s)
{
	sigemptyset(s);
	sigaddset(s, SIGALRM);
}

int64_t kl_irq_disable(void)
{
#ifdef KL_MOCK_TEST
	if (mt_on) {
		IRQ_DEPTH(1);
		return mt_irq_disable();
	}
#endif
	if (!kl_signals) {
		IRQ_DEPTH(1);
		return 0;
	}
	sigset_t s, old;
	alarm_set(&s);
	sigprocmask(SIG_BLOCK, &s, &old);
	IRQ_DEPTH(1);
	return !sigismember(&old, SIGALRM);
}

void kl_irq_restore(int64_t on)
{
	IRQ_DEPTH(-1);
#ifdef KL_MOCK_TEST
	if (mt_on) {
		mt_irq_restore(on);
		return;
	}
#endif
	if (!on)
		return;
	sigset_t s;
	alarm_set(&s);
	sigprocmask(SIG_UNBLOCK, &s, NULL);
}

void kl_irq_wait(int64_t on)
{
	if (!on)
		return;
#ifdef KL_MOCK_TEST
	if (mt_on) {
		mt_irq_wait(UINT64_MAX);
		return;
	}
#endif
	sigset_t cur;
	sigprocmask(SIG_SETMASK, NULL, &cur);
	sigdelset(&cur, SIGALRM);
	sigsuspend(&cur); /* returns after the handler ran, SIGALRM blocked again */
}

int64_t kl_irq_deadline(int64_t t, int64_t t_signed, int64_t scale)
{
#ifdef KL_TASKS
	return task_deadline(t, t_signed, scale);
#endif
	if (t_signed && t < 0)
		t = 0;
#ifdef KL_MOCK_TEST
	if (mt_on)
		return mt_deadline(t, scale);
#endif
	int64_t now = mono_ns(), unit = scale * 1000000;
	if ((uint64_t)t > (uint64_t)(INT64_MAX - now) / (uint64_t)unit)
		return INT64_MAX;
	return now + t * unit;
}

int64_t kl_irq_wait_until(int64_t until)
{
#ifdef KL_TASKS
	return task_wait_until(until);
#endif
#ifdef KL_MOCK_TEST
	if (mt_on)
		return mt_irq_wait_until(until);
#endif
	int64_t left = until - mono_ns();
	if (left <= 0)
		return 0;
	sigset_t cur;
	sigprocmask(SIG_SETMASK, NULL, &cur);
	sigdelset(&cur, SIGALRM);
	/* (macOS refuses a very long timeout.) */
	int64_t s = left / 1000000000;
	struct timespec ts = { s < 1000000 ? (time_t)s : 1000000, (long)(left % 1000000000) };
	pselect(0, NULL, NULL, NULL, &ts, &cur);
	return 1;
}

/* The clock of a program's waits, and its sleep: see the bare-metal ones. */
int64_t kl_clock_now(void)
{
#ifdef KL_MOCK_TEST
	if (mt_on)
		return mt_clock_now();
#endif
	return mono_ns();
}

void kl_clock_sleep(int64_t until)
{
#ifdef KL_MOCK_TEST
	if (mt_on) {
		mt_clock_sleep(until);
		return;
	}
#endif
	sigset_t cur;
	sigprocmask(SIG_SETMASK, NULL, &cur);
	sigdelset(&cur, SIGALRM);
	if (until == INT64_MAX) {
		sigsuspend(&cur);
		return;
	}
	int64_t left = until - mono_ns();
	if (left <= 0)
		return;
	/* (macOS refuses a very long timeout.) */
	int64_t s = left / 1000000000;
	struct timespec ts = { s < 1000000 ? (time_t)s : 1000000, (long)(left % 1000000000) };
	pselect(0, NULL, NULL, NULL, &ts, &cur);
}

/* (`wait REG within T`: the same clock.) */
int64_t kl_irq_poll_end(int64_t t, int64_t t_signed, int64_t scale)
{
	return kl_irq_deadline(t, t_signed, scale);
}

int64_t kl_irq_poll_over(int64_t until)
{
#ifdef KL_TASKS
	return task_poll_over(until);
#endif
#ifdef KL_MOCK_TEST
	if (mt_on)
		return mt_past(until);
#endif
	return mono_ns() >= until;
}

#ifdef KL_TASKS
static void task_event(void);
#endif
static void (*every_fn)(void);
/* The program's own thread: the one that started the timer. */
static pthread_t every_thread;

/* Several `every` handlers (milestone Q2): their count, periods (ms),
 * bodies (in declaration order) and next deadlines (ns on HOST_CLOCK),
 * and the timer that wakes the dispatcher at the earliest of those: a POSIX
 * one, or the one setitimer sets on macOS, which has no others. */
static int64_t every_n;
static const int64_t *every_ms;
static void (*const *every_bodies)(void);
static int64_t *every_next;
#ifndef __APPLE__
static timer_t every_timer;
#endif

/* Nanoseconds on HOST_CLOCK (async-signal-safe). */
static int64_t mono_ns(void)
{
	struct timespec t;
	clock_gettime(HOST_CLOCK, &t);
	return (int64_t)t.tv_sec * 1000000000 + t.tv_nsec;
}

/* Arm the timer, once, for the earliest deadline (TIMER_ABSTIME: a
 * deadline already past fires at once). */
static void every_arm(void)
{
	int64_t at = every_next[0];
	for (int64_t k = 1; k < every_n; k++)
		if (every_next[k] < at)
			at = every_next[k];
#ifdef __APPLE__
	/* Rounded up, and at least 1 us: 0 would disarm it. */
	int64_t left = at - mono_ns();
	int64_t us = left <= 0 ? 1 : (left + 999) / 1000;
	struct itimerval it;
	memset(&it, 0, sizeof it);
	it.it_value.tv_sec = (time_t)(us / 1000000);
	it.it_value.tv_usec = (suseconds_t)(us % 1000000);
	setitimer(ITIMER_REAL, &it, NULL);
#else
	struct itimerspec it;
	memset(&it, 0, sizeof it);
	it.it_value.tv_sec = (time_t)(at / 1000000000);
	it.it_value.tv_nsec = (long)(at % 1000000000);
	timer_settime(every_timer, TIMER_ABSTIME, &it, NULL);
#endif
}

/* The dispatcher of several `every` handlers, run from SIGALRM: each
 * handler whose deadline has come (by the clock read once, on entry) runs
 * once, in the order of their deadlines, those due at the same time in
 * declaration order (so a late wake-up runs them in the order a timely one
 * would have, as bare metal's dispatcher does). Its next deadline is the
 * next multiple of its period after the last one (never "now + period", so
 * nothing drifts); if that has passed too (the wake-up came a period or
 * more late), the runs missed are lost: it moves on to the first multiple
 * after now, as a periodic timer's lost signals and bare metal's latched
 * interrupt do. A handler that came due while the others ran waits for
 * the next signal: the timer, armed for a deadline already past, fires
 * again at once. */
static void every_dispatch(void)
{
	int64_t now = mono_ns();
	for (;;) {
		int64_t k = -1;
		for (int64_t j = 0; j < every_n; j++)
			if (every_next[j] <= now && (k < 0 || every_next[j] < every_next[k]))
				k = j;
		if (k < 0)
			break;
		every_bodies[k]();
		int64_t p = every_ms[k] * 1000000;
		int64_t next = every_next[k] + p;
		if (next <= now)
			next += ((now - next) / p + 1) * p;
		every_next[k] = next;
	}
	every_arm();
}

/* The `every` body runs in the signal handler. errno is the interrupted
 * code's: the body's system calls (write, ioctl) mustn't change it.
 * The timer signals the process, so with threads (linked C code's: Kl has
 * none) the kernel may pick any that doesn't block SIGALRM, as it does
 * while the program's own thread is in `critical` or has its mask set.
 * There the body would run beside the program, and kl_irq_wait would sleep
 * on: the signal is passed on to the program's thread, which takes it when
 * it unblocks it. (pthread_kill and pthread_self are async-signal-safe.) */
static void every_signal(int sig)
{
	int e = errno;
	if (pthread_self() != every_thread) {
		pthread_kill(every_thread, sig);
		errno = e;
		return;
	}
	kl_in_handler = 1;
	every_fn();
	kl_in_handler = 0;
#ifdef KL_TASKS
	task_event();
#endif
	errno = e;
}

/* Stop the timer (at exit, so that the body doesn't run while the
 * program ends). */
static void every_stop(void)
{
	/* SIGALRM blocked first, then the timer disarmed: a signal pending
	   or raised meanwhile stays pending, so no handler runs (and
	   re-arms the timer) after the stop (the review of Q2, N1). */
	sigset_t s;
	alarm_set(&s);
	sigprocmask(SIG_BLOCK, &s, NULL);
#ifndef __APPLE__
	if (every_n) {
		struct itimerspec off;
		memset(&off, 0, sizeof off);
		timer_settime(every_timer, 0, &off, NULL);
	} else
#endif
	{
		struct itimerval zero;
		memset(&zero, 0, sizeof zero);
		setitimer(ITIMER_REAL, &zero, NULL);
	}
}

/* `every MS ms { body }`: called by main before the program starts. The
 * body runs from SIGALRM, every MS ms (the first time MS ms from now).
 * While it runs, SIGALRM is blocked, so it doesn't nest.
 * setitimer's timer outlives exec: a program that calls C's execv itself
 * (lib/ never does; a child it starts has no timer) must first turn it off
 * with setitimer(ITIMER_REAL), or SIGALRM ends the new program. So it is
 * for several handlers on macOS (every_arm); a POSIX timer ends at exec. */
void kl_every_start(int64_t ms, void (*body)(void))
{
#ifdef KL_MOCK_TEST
	if (mt_on) {
		mt_every(1, &ms, &body);
		return;
	}
#endif
	every_fn = body;
	every_thread = pthread_self();
	fflush(stdout);
	kl_signals = 1;
	atexit(every_stop);
	struct sigaction sa;
	memset(&sa, 0, sizeof sa);
	sa.sa_handler = every_signal;
	sigemptyset(&sa.sa_mask);
	sa.sa_flags = SA_RESTART;
	sigaction(SIGALRM, &sa, NULL);
	struct itimerval it;
	it.it_interval.tv_sec = ms / 1000;
	it.it_interval.tv_usec = (ms % 1000) * 1000;
	it.it_value = it.it_interval;
	setitimer(ITIMER_REAL, &it, NULL);
}

/* Several `every` handlers (milestone Q2): called by main before the
 * program starts with their count n (2 or more), periods in ms and bodies,
 * in declaration order, and room for n deadlines. Each body runs every
 * period, the first time a period from now, from one signal handler
 * (every_dispatch), which a one-shot timer (every_arm) wakes
 * when the next of them is due: no signal comes while none is. (One
 * `every` keeps kl_every_start's periodic setitimer, which is as exact.) */
void kl_every_start_several(int64_t n, const int64_t *ms, void (*const *bodies)(void), int64_t *next)
{
#ifdef KL_MOCK_TEST
	if (mt_on) {
		mt_every(n, ms, bodies);
		return;
	}
#endif
	every_ms = ms;
	every_bodies = bodies;
	every_next = next;
	fflush(stdout);
#ifndef __APPLE__
	struct sigevent ev;
	memset(&ev, 0, sizeof ev);
	ev.sigev_notify = SIGEV_SIGNAL;
	ev.sigev_signo = SIGALRM;
	if (timer_create(CLOCK_MONOTONIC, &ev, &every_timer) != 0) {
		out_str(2, "every: timer_create failed\n");
		exit(1);
	}
#endif
	every_n = n;
	every_fn = every_dispatch;
	every_thread = pthread_self();
	kl_signals = 1;
	atexit(every_stop);
	struct sigaction sa;
	memset(&sa, 0, sizeof sa);
	sa.sa_handler = every_signal;
	sigemptyset(&sa.sa_mask);
	sa.sa_flags = SA_RESTART;
	sigaction(SIGALRM, &sa, NULL);
	int64_t start = mono_ns();
	for (int64_t k = 0; k < n; k++)
		next[k] = start + ms[k] * 1000000;
	every_arm();
}
#endif

#ifdef KL_MMIO_MOCK
static void mock_pass(int64_t ms);
#endif

/*
 * ---- tasks (`task NAME { ... }`, `run;`) --------------------------------
 *
 * Only in a program with a task (KL_TASKS; 2 if it links C code, which may
 * change what a task waits for). Each task has a stack of its own and runs
 * until a `wait`, where kl_task_turn and the others here switch back to
 * kl_task_run, the scheduler, on the stack of whoever said `run`.
 *
 * The scheduler goes round: in each round those whose time (`wait N ms`) is
 * up run on, the earliest first, then every other task that hasn't ended,
 * from its wait, which looks at its condition again. A round in which a task got on
 * (ended a wait, or itself) is followed by another at once. Else, by what the
 * tasks wait for:
 * - one polls (a register, C's variables, what a function says): bare
 *   metal and a test on the mock look again at once; elsewhere TASK_LOOKS rounds follow at once,
 *   later ones 1 ms apart, until a task gets on.
 * - else sleep until the first time waited for, or a handler; what the
 *   others wait for (Kl's variables, a queue) changes only in another task
 *   or a handler.
 * - none of those can come: a deadlock, which ends the program.
 *
 * A handler that has run adds 1 to task_events. The scheduler notes it
 * before a round, and sleeps, with interrupts off, only if it is still the
 * same: so no wake-up is lost.
 */
#ifdef KL_TASKS
/* What a task gave way for. */
enum { TASK_TURN, TASK_VARS, TASK_POLL, TASK_TIME, TASK_ENDED };

/* klc's record of a task (lower.kl run_tasks): five fields, and eight words
 * for the runtime. */
struct kl_task {
	void (*entry)(void);
	const char *name;
	int64_t name_len;
	char *stack; /* its lowest byte; NULL: made here */
	int64_t size;
	void *sp;
	int64_t state;
	int64_t until; /* INT64_MAX: no time */
	const struct kl_loc *loc; /* of the last wait */
	int64_t round; /* the last it ran in for its time */
	int64_t spare[3];
};

#define TASK_LOOKS 16
/* A checked build's end of the running stack; UINT64_MAX while SP moves from one to
 * another, when no address is in a dead frame. */
#ifdef KL_CHECKED
extern uint64_t kl_stack_lo;
#define TASK_STACK_LO(a) (kl_stack_lo = (a))
#else
#define TASK_STACK_LO(a) ((void)0)
#endif
static volatile int64_t task_events;
static struct kl_task *task_now; /* the one that runs */
void *kl_task_back; /* the scheduler's SP while a task runs */
static int task_running; /* in kl_task_run */
static int task_held; /* kl_task_hold */

/* kl_task_switch(&save, to): the registers a function must keep, on the
 * stack, then the other stack, whose registers lie there the same way. */
void kl_task_switch(void **save, void *to);
#if defined(__klausscpu__)
/* (r0 to r3 and r8 to r14 are the caller's to save, and the flags die at a
 * call.) */
#define TASK_REGS 5
__asm__("	.text\n	.p2align 3\n	.globl kl_task_switch\n	.type kl_task_switch, @function\n"
	"kl_task_switch:\n"
	"	push r15\n	push r4\n	push r5\n	push r6\n	push r7\n"
	"	getsp r12\n	stidx64 r12, r0, 0\n	setsp r1\n"
	"	pop r7\n	pop r6\n	pop r5\n	pop r4\n	pop r15\n	ret\n"
	"	.size kl_task_switch, .-kl_task_switch\n");
#elif defined(__x86_64__)
#define TASK_REGS 6
__asm__("	.text\n	.p2align 4\n	.globl kl_task_switch\n	.type kl_task_switch, @function\n"
	"kl_task_switch:\n"
	"	pushq %rbp\n	pushq %rbx\n	pushq %r12\n	pushq %r13\n	pushq %r14\n	pushq %r15\n"
	"	movq %rsp, (%rdi)\n	movq %rsi, %rsp\n"
	"	popq %r15\n	popq %r14\n	popq %r13\n	popq %r12\n	popq %rbx\n	popq %rbp\n	ret\n"
	"	.size kl_task_switch, .-kl_task_switch\n");
#elif defined(__aarch64__)
#ifdef __APPLE__
#define TASK_SYM "_kl_task_switch"
#else
#define TASK_SYM "kl_task_switch"
#endif
__asm__("	.text\n	.p2align 2\n	.globl " TASK_SYM "\n" TASK_SYM ":\n"
	"	sub sp, sp, #160\n	stp x29, x30, [sp]\n"
	"	stp x19, x20, [sp, #16]\n	stp x21, x22, [sp, #32]\n	stp x23, x24, [sp, #48]\n"
	"	stp x25, x26, [sp, #64]\n	stp x27, x28, [sp, #80]\n"
	"	stp d8, d9, [sp, #96]\n	stp d10, d11, [sp, #112]\n"
	"	stp d12, d13, [sp, #128]\n	stp d14, d15, [sp, #144]\n"
	"	mov x9, sp\n	str x9, [x0]\n	mov sp, x1\n"
	"	ldp d14, d15, [sp, #144]\n	ldp d12, d13, [sp, #128]\n"
	"	ldp d10, d11, [sp, #112]\n	ldp d8, d9, [sp, #96]\n"
	"	ldp x27, x28, [sp, #80]\n	ldp x25, x26, [sp, #64]\n"
	"	ldp x23, x24, [sp, #48]\n	ldp x21, x22, [sp, #32]\n	ldp x19, x20, [sp, #16]\n"
	"	ldp x29, x30, [sp]\n	add sp, sp, #160\n	ret\n");
#else
#error "tasks: no kl_task_switch for this CPU"
#endif

#ifdef KL_BAREMETAL
static volatile int kl_in_handler;
#endif

/* The end of a panic's message: whose it is (not of one in a handler, or of a
 * test whose program is paused in a task). */
static void task_note(void)
{
#ifdef KL_MOCK_TEST
	if (mt_on && mt_watching())
		return;
#endif
	if (!task_now || kl_in_handler)
		return;
	out_str(2, "in task `");
	out(2, task_now->name, task_now->name_len);
	out_str(2, "`\n");
}

/* A stack's last bytes, on bare metal: see TASK_PATTERN. */
#ifdef KL_BAREMETAL
#define TASK_BAND 4096
#else
#define TASK_BAND 0
#endif

_Noreturn static void task_overflow(const struct kl_loc *loc, const char *where)
{
	struct kl_task *t = task_now;
	if (loc) {
		panic_head(loc);
	} else {
		flush_stdout();
		if (kl_test_mode)
			out_str(2, "\001");
		out_str(2, "panic: ");
	}
	out_str(2, "the task `");
	out(2, t->name, t->name_len);
	out_str(2, "` overflowed its stack of ");
	out_i64(2, (t->size - TASK_BAND) / 1024);
	out_str(2, " KB");
	out_str(2, where);
	out_str(2, "\n");
	task_now = NULL; /* (the line says whose it is) */
	kl_exit(101);
}

#ifdef KL_BAREMETAL
/* No guard page here. klc starts a function with a look at kl_stack_limit
 * (lower.kl checked_fn): TASK_RESERVE above the end, for the functions
 * without the look (512 bytes at most), this runtime (printing an f64 takes
 * 3.5 KB) and an interrupt's handler on top. The handler's code has the look
 * too, with TASK_HANDLER_RESERVE for the functions it calls without. For C
 * code of the program's, the last TASK_BAND bytes hold a pattern, looked at
 * when the task gives way. */
#define TASK_RESERVE 8192
#define TASK_HANDLER_RESERVE 4096
#define TASK_PATTERN 0x6b6c5f7461736b21u
volatile uint64_t kl_stack_limit; /* 0 on `main`'s stack */
static uint64_t handler_limit;

/* (Called with SP moved to kl_task_back: lower.kl stack_check.) */
_Noreturn void kl_stack_overflow(const struct kl_loc *loc)
{
	kl_stack_limit = 0;
	task_overflow(loc, kl_in_handler ? ", in an interrupt's handler" : "");
}

/* Before and after a handler's body, interrupts off (machine.kl). */
void kl_task_handler_in(void)
{
	struct kl_task *t = task_now;
	uint64_t sp = (uint64_t)__builtin_frame_address(0);
	handler_limit = kl_stack_limit;
	/* (Whose stack is it? A switch may be half done.) */
	if (t && sp - (uint64_t)t->stack < (uint64_t)t->size)
		kl_stack_limit = (uint64_t)t->stack + TASK_BAND + TASK_HANDLER_RESERVE;
	else
		kl_stack_limit = 0;
	kl_in_handler = 1;
}

void kl_task_handler_out(void)
{
	kl_in_handler = 0;
	kl_stack_limit = handler_limit;
	task_events++;
}

static void band_fill(struct kl_task *t)
{
	for (int64_t i = 0; i < TASK_BAND / 8; i++)
		((uint64_t *)(void *)t->stack)[i] = TASK_PATTERN;
}

/* (Every `step`th word, from the top: C code comes from there.) */
static void band_check(struct kl_task *t, int64_t step)
{
	for (int64_t i = TASK_BAND / 8 - 1; i >= 0; i -= step)
		if (((volatile uint64_t *)(void *)t->stack)[i] != TASK_PATTERN) {
			kl_irq_disable();
			task_now = t;
			task_overflow(NULL, KL_TASKS == 2 ? ", in C code" : "");
		}
}
#else
#include <sys/mman.h>
#define TASK_GUARD (1 << 20)

static void task_event(void)
{
	task_events++;
}

#ifdef __klausscpu__
/* For lower.kl's BIG_FRAME: the end of the running task's stack, 0 on
 * `main`'s. (Called with SP moved to kl_task_back.) */
volatile uint64_t kl_stack_limit;
_Noreturn void kl_stack_overflow(const struct kl_loc *loc)
{
	kl_stack_limit = 0;
	kl_in_handler = 1; /* (_exit) */
	task_overflow(loc, "");
}
#define TASK_LIMIT(x) (kl_stack_limit = (x))
#else
#define TASK_LIMIT(x) ((void)0)
#endif

/* A stack that has run into its guard. On a stack of its own; the saved SP
 * is looked at too: on Linux a signal whose own frame has no room comes with
 * no address, and the first write near the end of a frame larger than the guard
 * (C code's, or at -O0 a parameter kept in the frame before klc's check) hits
 * below it. Only on the thread that runs the tasks: another's fault, or one
 * at any other address, isn't theirs. */
static struct sigaction task_old_segv, task_old_bus;
static pthread_t task_thread;
static void task_fault(int sig, siginfo_t *si, void *uc)
{
	struct kl_task *t = task_now;
	uintptr_t sp = 0;
#if defined(__x86_64__) && defined(__linux__)
	sp = (uintptr_t)((ucontext_t *)uc)->uc_mcontext.gregs[15]; /* REG_RSP */
#elif defined(__aarch64__) && defined(__APPLE__)
	sp = (uintptr_t)((ucontext_t *)uc)->uc_mcontext->__ss.__sp;
#elif defined(__klausscpu__)
	sp = (uintptr_t)((ucontext_t *)uc)->uc_mcontext.__sp;
#else
	(void)uc;
#endif
	uintptr_t a = (uintptr_t)si->si_addr;
#ifdef SI_KERNEL
	int no_frame = si->si_code == SI_KERNEL;
#else
	int no_frame = 0; /* (macOS doesn't say it; at address 0 it is a null pointer) */
#endif
	if (t && pthread_equal(pthread_self(), task_thread)) {
		uintptr_t lo = (uintptr_t)t->stack;
		if ((a >= lo - TASK_GUARD && a < lo) || (sp < lo && a < lo && a + 4096 > sp && a < sp + 4096) || (no_frame && sp >= lo - TASK_GUARD && sp < lo + 16384)) {
			kl_in_handler = 1; /* (_exit) */
			task_overflow(NULL, "");
		}
	}
	/* Not ours: as without this handler. */
	sigaction(sig, sig == SIGSEGV ? &task_old_segv : &task_old_bus, NULL);
}

static void task_guard(int on)
{
	static char *alt;
	if (!on) {
		sigaction(SIGSEGV, &task_old_segv, NULL);
		sigaction(SIGBUS, &task_old_bus, NULL);
		return;
	}
	task_thread = pthread_self();
	size_t n = 65536 + (size_t)SIGSTKSZ;
	if (!alt)
		alt = malloc(n);
	stack_t ss;
	memset(&ss, 0, sizeof ss);
	ss.ss_sp = alt;
	ss.ss_size = n;
	sigaltstack(&ss, NULL);
	struct sigaction sa;
	memset(&sa, 0, sizeof sa);
	sa.sa_sigaction = task_fault;
	sigfillset(&sa.sa_mask);
	sa.sa_flags = SA_SIGINFO | SA_ONSTACK;
	sigaction(SIGSEGV, &sa, &task_old_segv);
	sigaction(SIGBUS, &sa, &task_old_bus);
}
#endif

static void task_give(int64_t state, int64_t until)
{
	struct kl_task *t = task_now;
	t->state = state;
	t->until = until;
	TASK_STACK_LO(UINT64_MAX);
	kl_task_switch(&t->sp, kl_task_back);
	TASK_STACK_LO((uintptr_t)t->stack);
}

/* May the running code give way: a task's, `depth` deep in `critical`? (A
 * test on the mock whose program is paused in a task isn't that task.) */
static int task_can(int depth)
{
#ifdef KL_MOCK_TEST
	if (mt_on && mt_watching())
		return 0;
#endif
	return task_now && irq_depth == depth && !kl_in_handler && !task_held;
}

/* A task's first function. */
static void task_start(void)
{
	TASK_STACK_LO((uintptr_t)task_now->stack);
	task_now->entry();
	task_give(TASK_ENDED, INT64_MAX);
	__builtin_trap();
}

/* A `wait` starts: the others' turn. */
static const struct kl_loc *task_wait_loc; /* the last wait's */
void kl_task_turn(const struct kl_loc *loc)
{
	task_wait_loc = loc;
	if (!task_can(0))
		return;
	task_now->loc = loc;
	task_give(TASK_TURN, INT64_MAX);
}

/* `wait until` on Kl's variables, false so far, looked at with interrupts
 * off (`on`: kl_irq_disable's): sleeps, and turns them on. */
void kl_task_sleep(int64_t on)
{
	if (task_can(1)) {
		kl_irq_restore(on);
		task_give(TASK_VARS, INT64_MAX);
		return;
	}
#if KL_TASKS == 1
	/* In `main`, before or after its tasks, only a handler can help. */
#ifdef KL_BAREMETAL
	int none = !BM_INT_MASK;
#elif defined(KL_MOCK_TEST)
	int none = mt_on ? !mt_watching() && !mt_handler_n : !kl_signals;
#else
	int none = !kl_signals;
#endif
	if (none) {
		static const char msg[] = "this `wait` can never end: no task runs now, and no handler is on";
		kl_panic(msg, sizeof msg - 1, task_wait_loc);
	}
#endif
	kl_irq_wait(on);
	kl_irq_restore(on);
}

/* `wait until` on anything else, false so far. */
void kl_task_poll(void)
{
	if (task_can(0))
		task_give(TASK_POLL, INT64_MAX);
}

/* Until kl_task_release a task's waits don't give way: a library that sends
 * a text in one piece. */
void kl_task_hold(void)
{
	task_held++;
}

void kl_task_release(void)
{
	task_held--;
}

static int task_wait_time(int64_t until)
{
	if (!task_can(0))
		return 0;
	task_give(TASK_TURN, INT64_MAX);
	while (kl_clock_now() < until)
		task_give(TASK_TIME, until);
	return 1;
}

/* `wait QUEUE within T` (lib/queue.kl): kl_irq_deadline, before anything
 * else, and kl_irq_wait_until, in a `critical` of its own. */
static int64_t task_deadline(int64_t t, int64_t t_signed, int64_t scale)
{
	if (t_signed && t < 0)
		t = 0;
	int64_t now = kl_clock_now(), unit = scale * 1000000;
	int64_t until = (uint64_t)t > (uint64_t)(INT64_MAX - now) / (uint64_t)unit ? INT64_MAX : now + t * unit;
	if (task_can(0))
		task_give(TASK_TURN, INT64_MAX);
	return until;
}

static int64_t task_wait_until(int64_t until)
{
	if (kl_clock_now() >= until)
		return 0;
	if (task_can(1)) {
		/* (The `critical` it is called in ends and begins again.) */
#ifdef KL_BAREMETAL
		int64_t on = 1;
#elif defined(KL_MOCK_TEST)
		int64_t on = mt_on || kl_signals;
#else
		int64_t on = kl_signals;
#endif
		kl_irq_restore(on);
		task_give(TASK_VARS, until);
		kl_irq_disable();
		return 1;
	}
	kl_clock_sleep(until);
	return 1;
}

/* `wait REG within T` (lib/ready.kl): task_deadline, then this before each
 * look at the register: the others' turn, and is the time over? */
static int64_t task_poll_over(int64_t until)
{
	if (task_can(0))
		task_give(TASK_POLL, INT64_MAX);
	return kl_clock_now() >= until;
}

_Noreturn static void task_deadlock(struct kl_task *const *ts, int64_t n)
{
	flush_stdout();
	if (kl_test_mode)
		out_str(2, "\001");
	out_str(2, "deadlock: every task is waiting, and nothing can wake one\n");
	for (int64_t i = 0; i < n; i++) {
		struct kl_task *t = ts[i];
		if (t->state == TASK_ENDED)
			continue;
		out_str(2, "  task `");
		out(2, t->name, t->name_len);
		out_str(2, "` at ");
		out(2, t->loc->file, t->loc->file_len);
		out_str(2, ":");
		out_i64(2, t->loc->line);
		out_str(2, ":");
		out_i64(2, t->loc->col);
		out_str(2, "\n");
	}
	kl_exit(101);
}

static void task_make(struct kl_task *t, const struct kl_loc *loc)
{
#ifdef KL_BAREMETAL
	(void)loc;
	band_fill(t);
#else
	if (!t->stack) {
		char *p = mmap(NULL, TASK_GUARD + (size_t)t->size, PROT_NONE, MAP_PRIVATE | MAP_ANON, -1, 0);
		if (p == MAP_FAILED || mprotect(p + TASK_GUARD, (size_t)t->size, PROT_READ | PROT_WRITE) != 0) {
			static const char msg[] = "no memory for a task's stack";
			kl_panic(msg, sizeof msg - 1, loc);
		}
		t->stack = p + TASK_GUARD;
	}
#endif
	/* As kl_task_switch leaves a stack, about to return into task_start;
	 * above it a return address of 0, where a backtrace ends. */
	uint64_t *sp = (uint64_t *)(void *)(t->stack + t->size);
#if defined(__aarch64__)
	sp -= 20;
	memset(sp, 0, 160);
	sp[1] = (uint64_t)(uintptr_t)task_start;
#else
	*--sp = 0;
	*--sp = (uint64_t)(uintptr_t)task_start;
	for (int i = 0; i < TASK_REGS; i++)
		*--sp = 0;
#endif
	t->sp = sp;
	t->state = TASK_TURN;
	t->until = INT64_MAX;
	t->round = 0;
	t->loc = loc;
}

static void task_resume(struct kl_task *t)
{
#ifdef KL_CHECKED
	uint64_t lo = kl_stack_lo;
#endif
	TASK_STACK_LO(UINT64_MAX);
	task_now = t;
#ifdef KL_BAREMETAL
	/* (A handler in between puts back what it found.) */
	kl_stack_limit = (uintptr_t)t->stack + TASK_BAND + TASK_RESERVE;
#else
	TASK_LIMIT((uintptr_t)t->stack);
#endif
	kl_task_switch(&kl_task_back, t->sp);
#ifdef KL_BAREMETAL
	kl_stack_limit = 0;
	band_check(t, t->state == TASK_ENDED ? 1 : 128);
#else
	TASK_LIMIT(0);
#endif
	task_now = NULL;
#ifdef KL_CHECKED
	kl_stack_lo = lo;
#endif
}

/* `run a, b;`: the n tasks from their beginnings; returns when all have
 * ended. `handlers`: has the program any? */
void kl_task_run(struct kl_task *const *ts, int64_t n, int64_t handlers, const struct kl_loc *loc)
{
#ifdef KL_MOCK_TEST
	if (mt_on && mt_watching())
		mt_live("start tasks");
#endif
	if (task_running || irq_depth || kl_in_handler) {
		static const char msg[] = "`run` in a task, a handler or `critical`: only `main` can start tasks";
		kl_panic(msg, sizeof msg - 1, loc);
	}
	task_running = 1;
	for (int64_t i = 0; i < n; i++)
		task_make(ts[i], loc);
#ifndef KL_BAREMETAL
	task_guard(1);
#endif
	int64_t first = 0, round = 0;
	int looks = 0;
#ifdef KL_MMIO_MOCK
	int64_t began = kl_clock_now(), passed = 0;
#endif
	for (;;) {
		int64_t seen = task_events, until = INT64_MAX, left = 0, last = -1;
		int polls = 0, on_time = 0;
		round++;
		/* Those whose time is up, the earliest first. */
		for (int64_t now = 0;;) {
			struct kl_task *t = NULL;
			for (int64_t i = 0; i < n; i++)
				if (ts[i]->state == TASK_TIME && ts[i]->round != round && (!t || ts[i]->until < t->until))
					t = ts[i];
			if (t && !now)
				now = kl_clock_now();
			if (!t || t->until > now)
				break;
			t->round = round;
			task_resume(t);
			on_time = 1;
		}
		for (int64_t i = 0; i < n; i++) {
			int64_t k = first + i < n ? first + i : first + i - n;
			struct kl_task *t = ts[k];
			if (t->state != TASK_ENDED && t->state != TASK_TIME && t->round != round) {
				task_resume(t);
				if (t->state == TASK_TURN || t->state == TASK_ENDED)
					last = k;
			}
			if (t->state == TASK_ENDED)
				continue;
			left++;
			polls |= t->state == TASK_POLL;
			if (t->until < until)
				until = t->until;
		}
		if (!left)
			break;
		if (last >= 0 || on_time) {
			/* (Two that wait for one queue take turns.) */
			if (last >= 0)
				first = last + 1 < n ? last + 1 : 0;
			looks = 0;
			continue;
		}
		if (polls) {
#ifdef KL_MOCK_TEST
			/* (Each look moves the mock's clock.) */
			if (mt_on)
				continue;
#endif
#ifndef KL_BAREMETAL
			if (++looks > TASK_LOOKS) {
				int64_t ms = kl_clock_now() + 1000000;
				if (ms < until)
					until = ms;
			} else
#endif
				continue;
		} else if (until == INT64_MAX && !handlers) {
#if KL_TASKS == 1
			task_deadlock(ts, n);
#else
			until = kl_clock_now() + 1000000;
#endif
		}
		int64_t on = kl_irq_disable();
		if (task_events == seen)
			kl_clock_sleep(until);
		kl_irq_restore(on);
#ifdef KL_MMIO_MOCK
		/* (The mock's clock register passes by the same time.) */
		int64_t ms = (kl_clock_now() - began) / 1000000;
		mock_pass(ms - passed);
		passed = ms;
#endif
	}
#ifndef KL_BAREMETAL
	task_guard(0);
#endif
	task_running = 0;
}

/* `wait change` in a task (kl_mmio_wait): -1 where it can't give way. */
static uint64_t task_reg(uint64_t addr, const char *name, int64_t name_len, const struct kl_loc *loc);
static int64_t task_reg_wait(uint64_t addr, uint64_t mask, uint64_t old, int64_t t,
			     int64_t t_signed, int64_t scale, uint64_t *value,
			     const char *name, int64_t name_len, const struct kl_loc *loc)
{
	if (!task_can(0))
		return -1;
	int64_t until = INT64_MAX;
	if (scale)
		until = task_deadline(t, t_signed, scale);
	else
		task_give(TASK_TURN, INT64_MAX);
	for (;;) {
		*value = task_reg(addr, name, name_len, loc);
		if ((*value ^ old) & mask)
			return 1;
		if (kl_clock_now() >= until)
			return 0;
		task_give(TASK_POLL, until);
	}
}
#else
void kl_task_hold(void)
{
}

void kl_task_release(void)
{
}
#endif

/* `wait T ms|s`: at least T (signed if t_signed; a negative one is 0) times
 * scale ms pass, by kl_clock_now. Handlers run meanwhile. */
void kl_wait_time(int64_t t, int64_t t_signed, int64_t scale)
{
	if (t_signed && t < 0)
		t = 0;
#ifdef KL_MOCK_TEST
	/* (`wait 0 ms` takes 1 us, as a round of an empty loop does, or a loop
	 * of it would stop the test's clock.) */
	if (mt_on && !t && !mt_watching())
		kl_mock_poll();
#endif
	int64_t now = kl_clock_now(), unit = scale * 1000000, until = INT64_MAX - 1;
	if ((uint64_t)t <= (uint64_t)(until - now) / (uint64_t)unit)
		until = now + t * unit;
#ifdef KL_TASKS
	if (task_wait_time(until))
		return;
#endif
#ifdef KL_MMIO_MOCK
	mock_pass((until - now) / 1000000);
#endif
	while (kl_clock_now() < until) {
		int64_t on = kl_irq_disable();
		kl_clock_sleep(until);
		kl_irq_restore(on);
	}
}

/* ---- the heap ------------------------------------------------------- */

static int64_t n_allocs, n_frees;
#ifndef KL_BAREMETAL
/* Files lib/os.kl opened and hasn't closed (`kl_os_files`). */
static int64_t n_files;
#endif

#ifdef KL_LEAK_CHECK
#ifdef KL_MOCK_TEST
static int mt_unfinished(void);
#endif
static void leak_report(void)
{
#ifdef KL_MOCK_TEST
	/* (A paused program never drops what it owns.) */
	if (mt_unfinished())
		return;
#endif
	flush_stdout();
	out_str(2, "leak check: ");
	out_i64(2, n_allocs - n_frees);
	out_str(2, " allocations outstanding (");
	out_i64(2, n_allocs);
	out_str(2, " allocated, ");
	out_i64(2, n_frees);
	out_str(2, " freed)\n");
#ifndef KL_BAREMETAL
	if (n_files > 0) {
		out_str(2, "leak check: ");
		out_i64(2, n_files);
		out_str(2, n_files == 1 ? " file still open\n" : " files still open\n");
	}
#endif
}
#endif

#ifdef KL_MMIO_MOCK
static void mock_init(void);
#endif
#ifdef KL_CHECKED
static void stack_init(void);
#endif

/* Exit with `code`. On bare metal picolibc's exit doesn't run atexit
 * handlers, so the leak report is made here, with interrupts off so that
 * no handler runs while the program ends. Hosted, a panic in the `every`
 * body reports and leaves with _exit (exit isn't async-signal-safe);
 * otherwise the timer is stopped first. */
_Noreturn static void kl_exit(int code)
{
#ifdef KL_BAREMETAL
	__builtin_klausscpu_di();
#ifdef KL_LEAK_CHECK
	leak_report();
#endif
#else
#ifdef KL_MOCK_TEST
	if (mt_on && !mt_stuck)
		kl_in_handler = 0; /* no signal's: exit is safe */
#endif
	if (kl_in_handler) {
#ifdef KL_LEAK_CHECK
		leak_report(); /* out() only: async-signal-safe */
#endif
		_exit(code);
	}
	if (kl_signals)
		every_stop();
#endif
	fflush(stdout);
	fflush(stderr);
	exit(code);
}

/* Called first thing by main. */
void kl_rt_init(void)
{
#ifdef KL_CHECKED
	stack_init();
#endif
#if defined(KL_LEAK_CHECK) && !defined(KL_BAREMETAL)
	atexit(leak_report);
#endif
#ifdef KL_MMIO_MOCK
	mock_init();
#endif
}

/* The end of a bare-metal main: crt0 would halt when main returns,
 * without the leak report. */
_Noreturn void kl_rt_exit(int64_t code)
{
	kl_exit((int)code);
}

#ifndef KL_BAREMETAL
/*
 * ---- the os module (lib/os.kl, milestone S) ---------------------------
 *
 * lib/os.kl is Kl over the C library; these are what it can't do itself:
 * keep main's argc and argv, call `open` (a C variadic function), leave
 * through kl_exit (what `print` buffered is flushed, the `every` timer
 * stopped, the leak report made), make errno's message static, and count
 * open files for the leak report; and what C libraries do differently:
 * read errno, read the clock and sleep. Only a program that uses `os`
 * calls them (klc's main passes argc and argv then).
 */
/* A Kl str: klc's { ptr, i64 }. */
struct kl_str {
	const char *p;
	int64_t n;
};

/* A slice of strs: klc's { ptr, i64 }. */
struct kl_args {
	const struct kl_str *p;
	int64_t n;
};

static struct kl_str *os_args;
static int64_t os_argc;

/* Called by main, before Kl's main. The strs view argv's strings, which
 * live as long as the program. */
void kl_os_init(int64_t argc, char **argv)
{
	os_args = calloc(argc > 0 ? (size_t)argc : 1, sizeof *os_args);
	if (!os_args)
		return;
	os_argc = argc;
	for (int64_t i = 0; i < argc; i++) {
		os_args[i].p = argv[i];
		os_args[i].n = (int64_t)strlen(argv[i]);
	}
}

/* `os.args()`: a Kl `[]raw str`, { ptr, i64 }. */
void kl_os_args(struct kl_args *out)
{
	out->p = os_args;
	out->n = os_argc;
}

/* lib/os.kl's `getenv` has the C function's name. */
const char *kl_os_getenv(const char *name)
{
	return getenv(name);
}

/* Open `path` for reading (how 0), creating or truncating it for writing
 * (1), or for appending (2, created if missing): the descriptor, or
 * -errno. */
int64_t kl_os_open(const char *path, int64_t how)
{
	int flags = O_CLOEXEC;
	switch (how) {
	case 0:
		flags |= O_RDONLY;
		break;
	case 1:
		flags |= O_WRONLY | O_CREAT | O_TRUNC;
		break;
	default:
		flags |= O_WRONLY | O_CREAT | O_APPEND;
		break;
	}
	int fd;
	do
		fd = open(path, flags, 0666);
	while (fd < 0 && errno == EINTR);
	return fd < 0 ? -(int64_t)errno_linux(errno) : fd;
}

/* C's errno, as the last failed call left it, with Linux's number. */
int64_t kl_os_errno(void)
{
	return errno_linux(errno);
}

/* errno's message. glibc writes the one of an unknown code into a buffer
 * that its next call reuses (musl's are all constants); Kl keeps the str,
 * so that one is a constant here, and musl's "No error information" for
 * an unknown code is the same, so the PC and the board say the same. */
const char *kl_os_strerror(int64_t code)
{
	const char *m = code > 0 && code < 4096 ? strerror((int)errno_host(code)) : NULL;
	if (!m || strncmp(m, "Unknown error", 13) == 0 || strcmp(m, "No error information") == 0)
		return "unknown error";
	return m;
}

/* `os.now_ms`: milliseconds on HOST_CLOCK. */
#ifdef KL_MOCK_TEST
static uint64_t mt_now_ms(void);
static void mt_sleep_ms(uint64_t ms);
#endif
uint64_t kl_os_now_ms(void)
{
#ifdef KL_MOCK_TEST
	if (mt_on)
		return mt_now_ms();
#endif
	struct timespec ts = { 0, 0 };
	clock_gettime(HOST_CLOCK, &ts);
	return (uint64_t)ts.tv_sec * 1000 + (uint64_t)ts.tv_nsec / 1000000;
}

/* `os.sleep_ms`: until a deadline on HOST_CLOCK (TIMER_ABSTIME), so a
 * signal that ends the sleep early (each tick of the `every` handlers'
 * timer) adds neither its own time nor the timer's slack, as sleeping the
 * remainder again would. */
void kl_os_sleep_ms(uint64_t ms)
{
#ifdef KL_MOCK_TEST
	if (mt_on) {
		mt_sleep_ms(ms);
		return;
	}
#endif
	struct timespec end = { 0, 0 };
	clock_gettime(HOST_CLOCK, &end);
	end.tv_sec += (time_t)(ms / 1000);
	end.tv_nsec += (long)(ms % 1000 * 1000000);
	if (end.tv_nsec >= 1000000000) {
		end.tv_sec++;
		end.tv_nsec -= 1000000000;
	}
#ifdef __APPLE__
	/* No clock_nanosleep: what is left to the deadline, until it has come. */
	for (;;) {
		struct timespec now, d;
		clock_gettime(HOST_CLOCK, &now);
		d.tv_sec = end.tv_sec - now.tv_sec;
		d.tv_nsec = end.tv_nsec - now.tv_nsec;
		if (d.tv_nsec < 0) {
			d.tv_sec--;
			d.tv_nsec += 1000000000;
		}
		if (d.tv_sec < 0 || (d.tv_sec == 0 && d.tv_nsec == 0))
			return;
		if (d.tv_sec > 1000000)
			d.tv_sec = 1000000;
		nanosleep(&d, NULL);
	}
#else
	/* clock_nanosleep returns the error number itself (EINTR: again). */
	while (clock_nanosleep(HOST_CLOCK, TIMER_ABSTIME, &end, NULL) == EINTR)
		;
#endif
}

/* What `print` buffered, out before reading standard input (a prompt). */
void kl_os_flush(void)
{
	flush_stdout();
}

/* A file opened (+1) or closed (-1). */
void kl_os_files(int64_t delta)
{
	n_files += delta;
}

_Noreturn void kl_os_exit(int64_t code)
{
	kl_exit((int)code);
}

#ifdef KL_PROCESS
/*
 * ---- the process module (lib/process.kl, SH0) --------------------------
 *
 * Running a program, waiting for it, and making temporary files. Kl does
 * the rest (the poll loop that drains the pipes, the Strings).
 */
extern char **environ;
/* In glibc's and musl's headers only under _GNU_SOURCE; both libraries have them. */
extern int mkostemps(char *tmpl, int suffix_len, int flags);
#ifdef __APPLE__
/* (macOS has pipe2 only from version 27.) */
static int pipe_cloexec(int fds[2])
{
	if (pipe(fds) < 0)
		return -1;
	fcntl(fds[0], F_SETFD, FD_CLOEXEC);
	fcntl(fds[1], F_SETFD, FD_CLOEXEC);
	return 0;
}
#else
extern int pipe2(int fds[2], int flags);
#define pipe_cloexec(fds) pipe2((fds), O_CLOEXEC)
#endif

/* A pipe whose two ends are at least 3 and close-on-exec: the child's
 * descriptors 0 to 2 are set up by dup2, and a pipe end that happened to
 * be 1 or 2 (a parent with a closed standard stream) would be overwritten
 * or kept open by it. 0 or -errno (the C library's number). */
static int pipe_high(int fds[2])
{
	if (pipe_cloexec(fds) < 0)
		return -errno;
	for (int i = 0; i < 2; i++) {
		if (fds[i] >= 3)
			continue;
		int fd = fcntl(fds[i], F_DUPFD_CLOEXEC, 3);
		if (fd < 0) {
			int e = errno;
			close(fds[0]);
			close(fds[1]);
			return -e;
		}
		close(fds[i]);
		fds[i] = fd;
	}
	return 0;
}

/*
 * Starts `prog` (looked up in PATH) with the arguments argv_nul holds, each
 * ended by a NUL byte (argv_len bytes, and one more NUL after them; argv[0]
 * is `prog`). Standard input is
 * /dev/null when `capture` is set, else inherited, and with `capture`
 * standard output and error are pipes, whose read ends go to fds[0] and
 * fds[1]; otherwise all three are inherited. What `print` buffered is
 * written first, so a child's output follows it in order. The child has
 * an empty signal mask and the default SIGPIPE and SIGALRM. The pid, or
 * -errno.
 */
int64_t kl_os_spawn(const char *prog, const char *argv_nul, int64_t argv_len, int64_t capture, int64_t *fds)
{
	flush_stdout();
	/* The arguments are counted from the buffer (its length, then a NUL
	 * after it): safe code can set any field of Kl's Command. */
	int64_t argc = 0;
	for (const char *q = argv_nul; q < argv_nul + argv_len; q += strlen(q) + 1)
		argc++;
	char **argv = calloc((size_t)argc + 2, sizeof *argv);
	if (!argv)
		return -ENOMEM;
	argv[0] = (char *)prog;
	const char *p = argv_nul;
	for (int64_t i = 0; i < argc; i++) {
		argv[i + 1] = (char *)p;
		p += strlen(p) + 1;
	}
	int out[2] = {-1, -1}, err[2] = {-1, -1};
	posix_spawn_file_actions_t fa;
	posix_spawnattr_t at;
	int rc = posix_spawn_file_actions_init(&fa);
	if (rc) {
		free(argv);
		return -errno_linux(rc);
	}
	rc = posix_spawnattr_init(&at);
	if (rc) {
		posix_spawn_file_actions_destroy(&fa);
		free(argv);
		return -errno_linux(rc);
	}
	sigset_t none, dfl;
	sigemptyset(&none);
	sigemptyset(&dfl);
	sigaddset(&dfl, SIGPIPE);
	sigaddset(&dfl, SIGALRM);
	posix_spawnattr_setsigmask(&at, &none);
	posix_spawnattr_setsigdefault(&at, &dfl);
	posix_spawnattr_setflags(&at, POSIX_SPAWN_SETSIGMASK | POSIX_SPAWN_SETSIGDEF);
	pid_t pid = -1;
	if (capture) {
		rc = pipe_high(out);
		if (rc == 0) {
			rc = pipe_high(err);
			if (rc) {
				close(out[0]);
				close(out[1]);
				out[0] = out[1] = -1;
			}
		}
		if (rc) {
			rc = -rc;
		} else {
			rc = posix_spawn_file_actions_addopen(&fa, 0, "/dev/null", O_RDONLY, 0);
			if (!rc)
				rc = posix_spawn_file_actions_adddup2(&fa, out[1], 1);
			if (!rc)
				rc = posix_spawn_file_actions_adddup2(&fa, err[1], 2);
		}
	}
	if (!rc)
		rc = posix_spawnp(&pid, prog, &fa, &at, argv, environ);
	posix_spawn_file_actions_destroy(&fa);
	posix_spawnattr_destroy(&at);
	free(argv);
	if (out[1] >= 0) {
		close(out[1]);
		close(err[1]);
	}
	if (rc) {
		if (out[0] >= 0) {
			close(out[0]);
			close(err[0]);
		}
		return -(int64_t)errno_linux(rc);
	}
	if (capture) {
		fds[0] = out[0];
		fds[1] = err[0];
	}
	return pid;
}

/* Waits for `pid`: its exit code (0 to 255), 256 plus the signal that
 * ended it (+ 128 more if it dumped core), or -errno. A pid that isn't a
 * positive pid_t is refused (waitpid takes 0 and negative ones as "any
 * child" or a group). */
int64_t kl_os_wait(int64_t pid)
{
	int st;
	pid_t r;
	if (pid <= 0 || pid > INT_MAX)
		return -EINVAL;
	do
		r = waitpid((pid_t)pid, &st, 0);
	while (r < 0 && errno == EINTR);
	if (r < 0)
		return -(int64_t)errno_linux(errno);
	if (WIFEXITED(st))
		return WEXITSTATUS(st);
	if (WIFSIGNALED(st)) {
		int64_t v = 256 + sig_linux(WTERMSIG(st));
#ifdef WCOREDUMP
		if (WCOREDUMP(st))
			v += 128;
#endif
		return v;
	}
	return 256;
}

/* Makes a file (`dir` 0) or a directory (`dir` 1) from the template in
 * `tmpl`, a NUL-ended "...XXXXXX" (then `suffix_len` more bytes for a
 * file), rewriting it in place: the file's descriptor (close-on-exec), 0
 * for a directory, or -errno. The names are random and the file is
 * created with O_EXCL and mode 0600 (the directory 0700). */
int64_t kl_os_mktemp(char *tmpl, int64_t suffix_len, int64_t dir)
{
	if (dir)
		return mkdtemp(tmpl) ? 0 : -(int64_t)errno_linux(errno);
	int fd = mkostemps(tmpl, (int)suffix_len, O_CLOEXEC);
	return fd < 0 ? -(int64_t)errno_linux(errno) : fd;
}

/* What `path` is, following links: 1 a file, 2 a directory, 3 something
 * else, or -errno. */
int64_t kl_os_filetype(const char *path)
{
	struct stat st;
	if (stat(path, &st) < 0)
		return -(int64_t)errno_linux(errno);
	return S_ISREG(st.st_mode) ? 1 : S_ISDIR(st.st_mode) ? 2 : 3;
}

/* rmdir. 0 or -errno. */
int64_t kl_os_rmdir(const char *path)
{
	return rmdir(path) < 0 ? -(int64_t)errno_linux(errno) : 0;
}

/*
 * ---- the fs and child modules (lib/fs.kl, lib/child.kl, SH6a) ------------
 *
 * New functions only, compiled with the process module's (a program that
 * loads `process`, `fs` or `child` gets all of them). Each returns what it
 * did or -errno, so Kl needn't read errno across a call that may change it;
 * the ones that wrap a C function by its own name exist because a Kl module
 * can't both declare `rename` and define a `pub fn rename`.
 */

/* Opens a directory: a handle (the DIR pointer as a positive integer), or
 * -errno. */
int64_t kl_os_opendir(const char *path)
{
	DIR *d = opendir(path);
	return d ? (int64_t)(intptr_t)d : -(int64_t)errno_linux(errno);
}

void kl_os_closedir(int64_t dir)
{
	closedir((DIR *)(intptr_t)dir);
}

/* The next entry of the directory `dir` (not "." or ".."): 1 with its name
 * (NUL-ended, at most cap - 1 bytes) in `name` and its kind in *kind (1
 * file, 2 directory, 3 symbolic link, 4 other, as lstat says if the system
 * doesn't), 0 at the end, or -errno. */
int64_t kl_os_readdir(int64_t dir, char *name, int64_t cap, int64_t *kind)
{
	DIR *d = (DIR *)(intptr_t)dir;
	for (;;) {
		errno = 0;
		struct dirent *e = readdir(d);
		if (!e)
			return errno ? -(int64_t)errno_linux(errno) : 0;
		if (strcmp(e->d_name, ".") == 0 || strcmp(e->d_name, "..") == 0)
			continue;
		size_t n = strlen(e->d_name);
		if ((int64_t)n >= cap)
			return -errno_linux(ENAMETOOLONG);
		memcpy(name, e->d_name, n + 1);
		switch (e->d_type) {
		case DT_REG:
			*kind = 1;
			break;
		case DT_DIR:
			*kind = 2;
			break;
		case DT_LNK:
			*kind = 3;
			break;
		case DT_UNKNOWN: {
			struct stat st;
			if (fstatat(dirfd(d), e->d_name, &st, AT_SYMLINK_NOFOLLOW) < 0)
				*kind = 4;
			else
				*kind = S_ISREG(st.st_mode) ? 1 : S_ISDIR(st.st_mode) ? 2 : S_ISLNK(st.st_mode) ? 3 : 4;
			break;
		}
		default:
			*kind = 4;
		}
		return 1;
	}
}

/* lstat: 0 and out[0..6] = kind (1 file, 2 directory, 3 link, 4 other),
 * the permission bits (07777), the link count, uid, gid and size; or
 * -errno. (struct stat's layout differs between glibc and musl, so Kl
 * can't read it.) */
int64_t kl_os_lstat(const char *path, int64_t *out)
{
	struct stat st;
	if (lstat(path, &st) < 0)
		return -(int64_t)errno_linux(errno);
	out[0] = S_ISREG(st.st_mode) ? 1 : S_ISDIR(st.st_mode) ? 2 : S_ISLNK(st.st_mode) ? 3 : 4;
	out[1] = (int64_t)(st.st_mode & 07777);
	out[2] = (int64_t)st.st_nlink;
	out[3] = (int64_t)st.st_uid;
	out[4] = (int64_t)st.st_gid;
	out[5] = (int64_t)st.st_size;
	return 0;
}

int64_t kl_os_rename(const char *from, const char *to)
{
	return rename(from, to) < 0 ? -(int64_t)errno_linux(errno) : 0;
}

int64_t kl_os_chmod(const char *path, int64_t mode)
{
	return chmod(path, (mode_t)mode) < 0 ? -(int64_t)errno_linux(errno) : 0;
}

int64_t kl_os_fchown(int64_t fd, int64_t uid, int64_t gid)
{
	return fchown((int)fd, (uid_t)uid, (gid_t)gid) < 0 ? -(int64_t)errno_linux(errno) : 0;
}

/* The target of a link, not NUL-ended: its length, or -errno. */
int64_t kl_os_readlink(const char *path, char *buf, int64_t n)
{
	ssize_t r = readlink(path, buf, (size_t)n);
	return r < 0 ? -(int64_t)errno_linux(errno) : (int64_t)r;
}

/* `fs.exe_path`: the running program's executable, not NUL-ended: its
 * length, or -errno. */
int64_t kl_os_exe_path(char *buf, int64_t n)
{
#ifdef __APPLE__
	/* As it was started; realpath follows its links, as Linux's is. */
	char given[4 * PATH_MAX], real[PATH_MAX];
	uint32_t size = sizeof given;
	if (_NSGetExecutablePath(given, &size) != 0)
		return -errno_linux(ENAMETOOLONG);
	if (!realpath(given, real))
		return -(int64_t)errno_linux(errno);
	int64_t len = (int64_t)strlen(real);
	if (len > n)
		len = n;
	memcpy(buf, real, (size_t)len);
	return len;
#else
	return kl_os_readlink("/proc/self/exe", buf, n);
#endif
}

/* Like kl_os_wait, without waiting: 1000000 if the child is still running. */
int64_t kl_os_try_wait(int64_t pid)
{
	int st;
	pid_t r;
	if (pid <= 0 || pid > INT_MAX)
		return -EINVAL;
	do
		r = waitpid((pid_t)pid, &st, WNOHANG);
	while (r < 0 && errno == EINTR);
	if (r < 0)
		return -(int64_t)errno_linux(errno);
	if (r == 0)
		return 1000000;
	if (WIFEXITED(st))
		return WEXITSTATUS(st);
	if (WIFSIGNALED(st)) {
		int64_t v = 256 + sig_linux(WTERMSIG(st));
#ifdef WCOREDUMP
		if (WCOREDUMP(st))
			v += 128;
#endif
		return v;
	}
	return 256;
}

/* poll over n struct pollfd, restarted after a signal for the time that is
 * left (ms < 0: no limit): the number of descriptors with events, or
 * -errno. */
int64_t kl_os_poll(struct pollfd *fds, int64_t n, int64_t ms)
{
	struct timespec end;
	if (ms < 0)
		ms = -1;
	if (ms > 0) {
		clock_gettime(HOST_CLOCK, &end);
		end.tv_sec += ms / 1000;
		end.tv_nsec += (ms % 1000) * 1000000;
		if (end.tv_nsec >= 1000000000) {
			end.tv_sec++;
			end.tv_nsec -= 1000000000;
		}
	}
	for (;;) {
		int64_t left = ms;
		if (ms > 0) {
			struct timespec now;
			clock_gettime(HOST_CLOCK, &now);
			left = (end.tv_sec - now.tv_sec) * 1000 + (end.tv_nsec - now.tv_nsec + 999999) / 1000000;
			if (left < 0)
				left = 0;
			if (left > 2000000000)
				left = 2000000000;
		}
		int r = poll(fds, (nfds_t)n, (int)left);
		if (r >= 0)
			return r;
		if (errno != EINTR)
			return -(int64_t)errno_linux(errno);
	}
}

/* O_NONBLOCK on (on != 0) or off. 0 or -errno. */
int64_t kl_os_nonblock(int64_t fd, int64_t on)
{
	int fl = fcntl((int)fd, F_GETFL);
	if (fl < 0)
		return -(int64_t)errno_linux(errno);
	fl = on ? (fl | O_NONBLOCK) : (fl & ~O_NONBLOCK);
	return fcntl((int)fd, F_SETFL, fl) < 0 ? -(int64_t)errno_linux(errno) : 0;
}

/* kill, except that pid 0 and -1 (this group, everybody) are refused, and
 * so is a pid outside pid_t's range (checked before the cast, which would
 * turn 2^32 into 0 and 2^32 - 1 into -1). */
int64_t kl_os_kill(int64_t pid, int64_t sig)
{
	if (pid == 0 || pid == -1 || pid > INT_MAX || pid <= INT_MIN)
		return -EINVAL;
	return kill((pid_t)pid, (int)sig_host(sig)) < 0 ? -(int64_t)errno_linux(errno) : 0;
}

void kl_os_ignore_sigpipe(void)
{
	struct sigaction sa;
	memset(&sa, 0, sizeof sa);
	sa.sa_handler = SIG_IGN;
	sigemptyset(&sa.sa_mask);
	sigaction(SIGPIPE, &sa, NULL);
}

/* A pipe whose two ends are at least `min` and close-on-exec (see
 * pipe_high; `min` is above every descriptor number the child is given). */
static int pipe_min(int fds[2], int min)
{
	if (pipe(fds) < 0)
		return -errno;
	for (int i = 0; i < 2; i++) {
		int fd = fcntl(fds[i], F_DUPFD_CLOEXEC, min);
		if (fd < 0) {
			int e = errno;
			close(fds[0]);
			close(fds[1]);
			return -e;
		}
		close(fds[i]);
		fds[i] = fd;
	}
	return 0;
}

/*
 * Starts `prog` (looked up in this process's PATH) with the arguments
 * argv_nul holds (argv_len bytes, each ended by a NUL, and one more NUL
 * after them; argv[0] is `prog`). The environment is this process's (or,
 * with flags & 2, empty) changed by env_nul's entries (env_len bytes, each
 * ended by a NUL): `NAME=VALUE` sets and `NAME` removes. flags & 1 puts the
 * child in a process group of its own. `spec` is nspec pairs (the child's
 * descriptor number, how): 0 inherited as it is, 1 a pipe the child reads
 * (out[i] is the end this process writes), 2 a pipe the child writes
 * (out[i] is the end this process reads), 3 /dev/null; out[i] is -1
 * otherwise. This process's ends are close-on-exec. What `print` buffered
 * is written first. The child has an empty signal mask and the default
 * SIGPIPE and SIGALRM. The pid, or -errno.
 */
int64_t kl_os_spawn2(const char *prog, const char *argv_nul, int64_t argv_len, const char *env_nul, int64_t env_len, int64_t flags,
		     const int64_t *spec, int64_t nspec, int64_t *out)
{
	flush_stdout();
	for (int64_t i = 0; i < nspec; i++) {
		out[i] = -1;
		if (spec[2 * i] < 0 || spec[2 * i] > 1023 || spec[2 * i + 1] < 0 || spec[2 * i + 1] > 3)
			return -EINVAL;
		for (int64_t j = 0; j < i; j++)
			if (spec[2 * j] == spec[2 * i])
				return -EINVAL;
	}
	int64_t argc = 0, envc = 0;
	for (const char *q = argv_nul; q < argv_nul + argv_len; q += strlen(q) + 1)
		argc++;
	for (const char *q = env_nul; q < env_nul + env_len; q += strlen(q) + 1)
		envc++;
	char **argv = calloc((size_t)argc + 2, sizeof *argv);
	if (!argv)
		return -ENOMEM;
	argv[0] = (char *)prog;
	const char *p = argv_nul;
	for (int64_t i = 0; i < argc; i++) {
		argv[i + 1] = (char *)p;
		p += strlen(p) + 1;
	}
	/* The environment: the old entries the changes don't name, then the
	 * settings. */
	size_t nold = 0;
	if (!(flags & 2))
		for (char **e = environ; e && *e; e++)
			nold++;
	char **envp = calloc(nold + (size_t)envc + 1, sizeof *envp);
	if (!envp) {
		free(argv);
		return -ENOMEM;
	}
	size_t ne = 0;
	if (!(flags & 2)) {
		for (char **e = environ; e && *e; e++) {
			int named = 0;
			const char *q = env_nul;
			for (int64_t k = 0; k < envc && !named; k++, q += strlen(q) + 1) {
				size_t kl = strcspn(q, "=");
				if (strncmp(*e, q, kl) == 0 && (*e)[kl] == '=')
					named = 1;
			}
			if (!named)
				envp[ne++] = *e;
		}
	}
	{
		const char *q = env_nul;
		for (int64_t k = 0; k < envc; k++, q += strlen(q) + 1)
			if (strchr(q, '='))
				envp[ne++] = (char *)q;
	}
	int min = 3;
	for (int64_t i = 0; i < nspec; i++)
		if (spec[2 * i] + 1 > min)
			min = (int)spec[2 * i] + 1;
	posix_spawn_file_actions_t fa;
	posix_spawnattr_t at;
	int rc = posix_spawn_file_actions_init(&fa);
	if (rc) {
		free(argv);
		free(envp);
		return -errno_linux(rc);
	}
	rc = posix_spawnattr_init(&at);
	if (rc) {
		posix_spawn_file_actions_destroy(&fa);
		free(argv);
		free(envp);
		return -errno_linux(rc);
	}
	sigset_t none, dfl;
	sigemptyset(&none);
	sigemptyset(&dfl);
	sigaddset(&dfl, SIGPIPE);
	sigaddset(&dfl, SIGALRM);
	posix_spawnattr_setsigmask(&at, &none);
	posix_spawnattr_setsigdefault(&at, &dfl);
	short af = POSIX_SPAWN_SETSIGMASK | POSIX_SPAWN_SETSIGDEF;
	if (flags & 1) {
		posix_spawnattr_setpgroup(&at, 0);
		af |= POSIX_SPAWN_SETPGROUP;
	}
	posix_spawnattr_setflags(&at, af);
	/* The child's ends (closed here once it has them) and this process's. */
	int64_t childend[64];
	for (int i = 0; i < 64; i++)
		childend[i] = -1;
	if (nspec > 64)
		rc = EINVAL;
	for (int64_t i = 0; i < nspec && !rc; i++) {
		int64_t fd = spec[2 * i], how = spec[2 * i + 1];
		childend[i] = -1;
		if (how == 1 || how == 2) {
			int pp[2];
			int r = pipe_min(pp, min);
			if (r) {
				rc = -r;
				break;
			}
			childend[i] = how == 1 ? pp[0] : pp[1];
			out[i] = how == 1 ? pp[1] : pp[0];
			rc = posix_spawn_file_actions_adddup2(&fa, (int)childend[i], (int)fd);
		} else if (how == 3) {
			rc = posix_spawn_file_actions_addopen(&fa, (int)fd, "/dev/null", fd == 0 ? O_RDONLY : O_RDWR, 0);
		}
	}
	pid_t pid = -1;
	if (!rc)
		rc = posix_spawnp(&pid, prog, &fa, &at, argv, envp);
	posix_spawn_file_actions_destroy(&fa);
	posix_spawnattr_destroy(&at);
	free(argv);
	free(envp);
	for (int64_t i = 0; i < nspec && i < 64; i++)
		if (childend[i] >= 0)
			close((int)childend[i]);
	if (rc) {
		for (int64_t i = 0; i < nspec; i++)
			if (out[i] >= 0) {
				close((int)out[i]);
				out[i] = -1;
			}
		return -(int64_t)errno_linux(rc);
	}
	return pid;
}
#endif /* KL_PROCESS: compiled only for a program that loads lib/process.kl, fs or child */
#endif

/* What an automatic drop of a checked build is dropping (milestone A,
 * klc sets it around each drop's code), named in its panics. */
const char *kl_dropping;

_Noreturn static void panic_msg(const char *msg, const struct kl_loc *loc)
{
	panic_head(loc);
	out_str(2, msg);
	if (kl_dropping) {
		out_str(2, " (");
		out_str(2, kl_dropping);
		out_str(2, ")");
	}
	out_str(2, "\n");
	panic_exit();
}

#ifdef KL_CHECKED
/*
 * ---- checked builds (klc --checked) ------------------------------------------
 *
 * Every heap block is in a table of (start, end, state), sorted by address
 * and searched by bisection. free() and a [dyn] array's growth don't give
 * memory back: the block stays in the table, marked freed (or moved by
 * growth) and filled with POISON, so no later allocation can reuse its
 * addresses, and any access to it is known for what it is. Memory only
 * grows; this is a mode for testing.
 *
 * The generated code checks an access of n bytes at a through
 * kl_check_slow(a, n, sp, loc), after its own fast path (klc's @kl.check):
 * an address outside [kl_heap_lo, kl_heap_hi), the lowest and highest heap
 * addresses ever allocated, and outside the dead part of the stack, needs
 * no lookup. sp is the caller's stack pointer: the stack grows down (on
 * x86_64 and KlaussCPU alike), so an address in [kl_stack_lo, sp) is in a
 * frame that has returned. Anything else (globals, string literals) is
 * fine.
 *
 * Interrupt handlers (bare metal) and the `every` signal handler (Linux)
 * may check accesses, so they read the table, but they can't allocate or
 * free (check.rs rejects the heap there). The main program changes the
 * table with interrupts off (SIGALRM blocked), so a handler never sees it
 * half updated. A handler's own checks see its own stack pointer, which is
 * below the frames it interrupted: those stay live.
 */
enum { BLOCK_LIVE, BLOCK_FREED, BLOCK_MOVED_DYN, BLOCK_MOVED_STRING };

struct kl_block {
	uintptr_t start;
	uintptr_t end;
	int64_t state;
};

#define POISON 0xA5

static struct kl_block *blocks;
static int64_t n_blocks, cap_blocks;

/* Read by klc's fast path. */
uint64_t kl_heap_lo, kl_heap_hi;
uint64_t kl_stack_lo = UINT64_MAX;

/*
 * A cache of live blocks, by the 64-byte granule of an address that was
 * looked up: klc's fast path reads it (as `[4096 x { i64, i64 }]`), and a
 * hit needs no call. An entry is a live block's [start, end), or empty
 * (end 0). block_retire clears the entries of the block it retires.
 * Only the main program fills entries, never a handler (on bare metal a
 * fill happens with interrupts off, and only when they were on, so not in
 * a handler or `critical`; hosted, not in the `every` signal handler).
 * A fill empties the entry first and sets its end last, so a handler that
 * interrupts it sees an empty entry or a whole one: never a start and an
 * end from different blocks.
 */
#define CACHE_SLOTS 4096
struct kl_cache_entry {
	volatile uint64_t start, end;
};
struct kl_cache_entry kl_check_cache[CACHE_SLOTS];

static unsigned cache_slot(uintptr_t a)
{
	return (unsigned)(a >> 6) & (CACHE_SLOTS - 1);
}

static void cache_fill(uintptr_t a, uintptr_t start, uintptr_t end)
{
	struct kl_cache_entry *c = &kl_check_cache[cache_slot(a)];
#ifdef KL_BAREMETAL
	unsigned on = __builtin_klausscpu_di();
	if (on) {
		c->start = start;
		c->end = end;
	}
	__builtin_klausscpu_ei(on);
#else
	if (kl_in_handler)
		return;
	c->end = 0;
	c->start = start;
	c->end = end;
#endif
}

/* Interrupts (bare metal) or SIGALRM (hosted) off around table changes. */
static int64_t table_lock(void)
{
#ifdef KL_BAREMETAL
	return __builtin_klausscpu_di();
#else
	return kl_irq_disable();
#endif
}

static void table_unlock(int64_t on)
{
#ifdef KL_BAREMETAL
	__builtin_klausscpu_ei(on);
#else
	kl_irq_restore(on);
#endif
}

/* The index of the block holding address a, or -1. */
static int64_t block_find(uintptr_t a)
{
	int64_t lo = 0, hi = n_blocks;
	while (lo < hi) { /* the first block starting after a */
		int64_t mid = lo + (hi - lo) / 2;
		if (blocks[mid].start <= a)
			lo = mid + 1;
		else
			hi = mid;
	}
	if (lo > 0 && a < blocks[lo - 1].end)
		return lo - 1;
	return -1;
}

static void block_add(void *p, int64_t bytes, const struct kl_loc *loc)
{
	uintptr_t start = (uintptr_t)p, end = start + (uint64_t)bytes;
	int64_t on = table_lock();
	if (n_blocks == cap_blocks) {
		int64_t cap = cap_blocks ? cap_blocks * 2 : 256;
		struct kl_block *nb = malloc((size_t)cap * sizeof *nb);
		if (!nb) {
			table_unlock(on);
			panic_msg("out of memory", loc);
		}
		if (n_blocks)
			memcpy(nb, blocks, (size_t)n_blocks * sizeof *nb);
		free(blocks);
		blocks = nb;
		cap_blocks = cap;
	}
	/* malloc's addresses mostly grow (nothing is given back), so the new
	 * block usually goes at the end. */
	int64_t at = n_blocks;
	if (at > 0 && blocks[at - 1].start > start) {
		int64_t lo = 0, hi = n_blocks;
		while (lo < hi) {
			int64_t mid = lo + (hi - lo) / 2;
			if (blocks[mid].start < start)
				lo = mid + 1;
			else
				hi = mid;
		}
		at = lo;
		memmove(&blocks[at + 1], &blocks[at], (size_t)(n_blocks - at) * sizeof *blocks);
	}
	blocks[at].start = start;
	blocks[at].end = end;
	blocks[at].state = BLOCK_LIVE;
	n_blocks++;
	if (kl_heap_hi == 0 || start < kl_heap_lo)
		kl_heap_lo = start;
	if (end > kl_heap_hi)
		kl_heap_hi = end;
	table_unlock(on);
}

/* Retire block k: poison it and mark it (never given back to malloc),
 * and forget it in the cache. */
static void block_retire(int64_t k, int64_t state)
{
	int64_t on = table_lock();
	uintptr_t start = blocks[k].start, end = blocks[k].end;
	blocks[k].state = state;
	if ((end - start) / 64 + 1 >= CACHE_SLOTS) {
		for (unsigned i = 0; i < CACHE_SLOTS; i++)
			if (kl_check_cache[i].start == start)
				kl_check_cache[i].end = 0;
	} else {
		for (uintptr_t g = start & ~(uintptr_t)63; g < end; g += 64)
			if (kl_check_cache[cache_slot(g)].start == start)
				kl_check_cache[cache_slot(g)].end = 0;
	}
	table_unlock(on);
	/* Handlers never touch the heap (check.rs): no need to keep them out
	 * for this, which can take a while. */
	memset((void *)start, POISON, end - start);
}

/* The message for an access to (or free of) a retired block. */
static const char *retired_msg(int64_t state, const char *what)
{
	switch (state) {
	case BLOCK_MOVED_DYN:
		return what[0] == 'u' ? "use after free: the [dyn] array grew and moved its elements"
				      : "double free: the [dyn] array grew and moved its elements";
	case BLOCK_MOVED_STRING:
		return what[0] == 'u' ? "use after free: the String grew and moved its bytes"
				      : "double free: the String grew and moved its bytes";
	default:
		return what;
	}
}

/* An access of n bytes at a (n > 0), by code whose stack pointer is sp. */
void kl_check_slow(const void *p, int64_t n, const void *sp, const struct kl_loc *loc)
{
	uintptr_t a = (uintptr_t)p;
	if (n <= 0)
		return;
	int64_t k = block_find(a);
	if (k >= 0) {
		if (blocks[k].state != BLOCK_LIVE)
			panic_msg(retired_msg(blocks[k].state, "use after free"), loc);
		if ((uint64_t)n > blocks[k].end - a)
			panic_msg("use of memory past the end of its allocation", loc);
		cache_fill(a, blocks[k].start, blocks[k].end);
		return;
	}
	if (a >= kl_stack_lo && a < (uintptr_t)sp)
		panic_msg("use of a dead stack frame (a pointer or slice outlived the function it pointed into)", loc);
}

/* free(p) of a pointer, a slice's data or a [dyn] array's or String's. */
/* A live value of a type with a `Drop` is all zero where it is dropped
 * automatically (milestone A, plan §27.4.1): its `drop` doesn't run (W's
 * rule). Told once per place, on stderr; the program goes on. */
void kl_zero_drop(const struct kl_loc *loc, const char *what)
{
	static const struct kl_loc *told[64];
	static const char *told_what[64];
	for (int i = 0; i < 64 && told[i]; i++)
		if (told[i] == loc && told_what[i] == what)
			return;
	for (int i = 0; i < 64; i++)
		if (!told[i]) {
			told[i] = loc;
			told_what[i] = what;
			break;
		}
	flush_stdout();
	out_str(2, "klc checked: ");
	out_str(2, what);
	out_str(2, " at ");
	out(2, loc->file, loc->file_len);
	out_str(2, ":");
	out_i64(2, loc->line);
	out_str(2, ":");
	out_i64(2, loc->col);
	out_str(2, ", so its `drop` doesn't run\n");
}

void kl_free_at(void *p, const struct kl_loc *loc)
{
	if (!p)
		return;
	int64_t k = block_find((uintptr_t)p);
	if (k < 0)
		panic_msg("free of memory that was not allocated", loc);
	if (blocks[k].start != (uintptr_t)p)
		panic_msg("free of a pointer into the middle of an allocation", loc);
	if (blocks[k].state != BLOCK_LIVE)
		panic_msg(retired_msg(blocks[k].state, "double free"), loc);
	block_retire(k, BLOCK_FREED);
	n_frees++;
}

/* Where the stack can be: from kl_stack_lo up. An address below the
 * caller's stack pointer and above kl_stack_lo is in a dead frame. */
#ifdef KL_BAREMETAL
extern char __heap_end[], _stack_top[];
#else
#include <sys/resource.h>
#endif

static void stack_init(void)
{
	char here;
	uintptr_t sp = (uintptr_t)&here;
#ifdef KL_BAREMETAL
	/* klausscpu.ld: the heap ends 64 KiB below the top of RAM, where the
	 * stack starts. */
	if (sp > (uintptr_t)__heap_end && sp <= (uintptr_t)_stack_top)
		kl_stack_lo = (uintptr_t)__heap_end;
#else
	/* The main thread's stack can grow to RLIMIT_STACK below its top (a
	 * little above here); with no limit, assume 256 MiB. */
	struct rlimit rl;
	uint64_t lim = 256u << 20;
	if (getrlimit(RLIMIT_STACK, &rl) == 0 && rl.rlim_cur != RLIM_INFINITY && rl.rlim_cur < lim)
		lim = rl.rlim_cur;
	kl_stack_lo = sp > lim ? sp - lim : 0;
#endif
}
#endif

#if defined(KL_CHECKED) && defined(__APPLE__)
/* A checked build's blocks on macOS, whose malloc gives addresses in no
 * order: block_add would move the table's upper part at every allocation
 * (three million blocks took minutes). A checked build gives nothing back,
 * so its blocks are cut one after another from one 64 GiB reservation (the
 * pages come, zeroed, as they are touched), with 16 bytes or more between
 * two, as malloc's header leaves on Linux. NULL when it is used up or
 * can't be had: the caller then asks malloc. */
#include <sys/mman.h>
static char *arena_at, *arena_end;
static void *arena_get(size_t bytes, size_t align)
{
	static int tried;
	const size_t size = (size_t)64 << 30;
	if (!tried) {
		tried = 1;
		void *m = mmap(NULL, size, PROT_READ | PROT_WRITE,
			       MAP_PRIVATE | MAP_ANON | MAP_NORESERVE, -1, 0);
		if (m != MAP_FAILED) {
			arena_at = m;
			arena_end = arena_at + size;
		}
	}
	if (align < 16)
		align = 16;
	size_t left = (size_t)(arena_end - arena_at);
	size_t skip = -(uintptr_t)arena_at & (align - 1);
	if (skip > left || left - skip < 32 || bytes > left - skip - 32)
		return NULL;
	char *p = arena_at + skip;
	arena_at = p + ((bytes + 31) & ~(size_t)15);
	return p;
}
#else
#define arena_get(bytes, align) NULL
#endif

/* A heap block of `bytes` (> 0) bytes, `align`-aligned (milestone Q2): the
 * C library's malloc for 8 or less (what every target's gives), else its
 * posix_memalign (glibc's, musl's and picolibc's), whose blocks free()
 * takes back as any other. NULL when there's no memory. */
static void *heap_get(size_t bytes, int64_t align)
{
	void *p = arena_get(bytes, (size_t)align);
	if (p)
		return p;
	if (align <= 8)
		return malloc(bytes);
	if (posix_memalign(&p, (size_t)align, bytes) != 0)
		return NULL;
	return p;
}

/* n zeroed elements of `size` bytes, `align`-aligned. */
static void *alloc_zeroed(int64_t n, int64_t size, int64_t align, const struct kl_loc *loc)
{
	if (n < 0)
		panic_msg("alloc with a negative length", loc);
	int64_t bytes;
	if (size < 0 || __builtin_mul_overflow(n, size, &bytes))
		panic_msg("out of memory", loc);
	/* At least one byte, so every alloc gives a distinct, freeable block. */
	void *p = arena_get(bytes > 0 ? (size_t)bytes : 1, (size_t)align);
	if (p) {
		/* zeroed already */
	} else if (align <= 8) {
		p = calloc(1, bytes > 0 ? (size_t)bytes : 1);
	} else {
		p = heap_get(bytes > 0 ? (size_t)bytes : 1, align);
		if (p)
			memset(p, 0, bytes > 0 ? (size_t)bytes : 1);
	}
	if (!p)
		panic_msg("out of memory", loc);
#ifdef KL_CHECKED
	block_add(p, bytes > 0 ? bytes : 1, loc);
#endif
	n_allocs++;
	return p;
}

/* n zeroed elements of `size` bytes: alloc(T) and alloc([]T, n). */
void *kl_alloc(int64_t n, int64_t size, const struct kl_loc *loc)
{
	return alloc_zeroed(n, size, 8, loc);
}

/* The same for a type aligned beyond 8 (milestone Q2): klc calls this one
 * only then, so other programs' IR is as before. */
void *kl_alloc_aligned(int64_t n, int64_t size, int64_t align, const struct kl_loc *loc)
{
	return alloc_zeroed(n, size, align, loc);
}

void kl_free(void *p)
{
	if (p) {
		n_frees++;
		free(p);
	}
}

/* [dyn]T and String: data, len, cap (klc's { ptr, i64, i64 }). */
struct kl_dyn {
	char *data;
	int64_t len;
	int64_t cap;
};

/* Make room for `extra` more elements of `size` bytes, doubling (for a
 * String when `string`, for the checked build's messages), the elements
 * `align`-aligned (beyond 8 for an over-aligned type, milestone Q2: then
 * a new block and a copy, as realloc keeps only malloc's alignment). */
static void dyn_reserve(struct kl_dyn *d, int64_t extra, int64_t size,
			const struct kl_loc *loc, int string, int64_t align)
{
	(void)string;
#ifdef KL_CHECKED
	/* A handle whose elements were freed, or moved by another copy's
	 * growth: appending would write freed memory. */
	int64_t k = -1;
	if (d->data) {
		k = block_find((uintptr_t)d->data);
		if (k >= 0 && blocks[k].state != BLOCK_LIVE)
			panic_msg(retired_msg(blocks[k].state, "use after free"), loc);
	}
#endif
	int64_t need;
	if (__builtin_add_overflow(d->len, extra, &need))
		panic_msg("out of memory", loc);
	if (need <= d->cap)
		return;
	int64_t cap = d->cap ? d->cap : 4;
	while (cap < need)
		if (__builtin_mul_overflow(cap, 2, &cap))
			panic_msg("out of memory", loc);
	int64_t bytes;
	if (size < 0 || __builtin_mul_overflow(cap, size, &bytes))
		panic_msg("out of memory", loc);
#ifdef KL_CHECKED
	/* Never realloc: the old block is kept, poisoned, so that views of
	 * it are caught. */
	uint64_t old_bytes = k >= 0 ? blocks[k].end - blocks[k].start : (uint64_t)(d->len * size);
	char *p = heap_get(bytes > 0 ? (size_t)bytes : 1, align);
	if (!p)
		panic_msg("out of memory", loc);
	block_add(p, bytes > 0 ? bytes : 1, loc);
	if (d->data) {
		memcpy(p, d->data, old_bytes);
		if ((k = block_find((uintptr_t)d->data)) >= 0)
			block_retire(k, string ? BLOCK_MOVED_STRING : BLOCK_MOVED_DYN);
	}
#else
	char *p;
	if (align <= 8) {
		p = realloc(d->data, bytes > 0 ? (size_t)bytes : 1);
	} else {
		p = heap_get(bytes > 0 ? (size_t)bytes : 1, align);
		if (p && d->data) {
			memcpy(p, d->data, (size_t)(d->len * size));
			free(d->data);
		}
	}
	if (!p)
		panic_msg("out of memory", loc);
#endif
	if (!d->data)
		n_allocs++;
	d->data = p;
	d->cap = cap;
}

void kl_dyn_reserve(struct kl_dyn *d, int64_t extra, int64_t size,
		    const struct kl_loc *loc)
{
	dyn_reserve(d, extra, size, loc, 0, 8);
}

/* The same for elements aligned beyond 8 (milestone Q2). */
void kl_dyn_reserve_aligned(struct kl_dyn *d, int64_t extra, int64_t size,
			    int64_t align, const struct kl_loc *loc)
{
	dyn_reserve(d, extra, size, loc, 0, align);
}

/*
 * One value of `append(&s, a, b, ...)` on a String, as klc lays it out
 * ({ i64, ptr, i64 }): kind 0 bytes (p, n), 1 a signed integer (n),
 * 2 an unsigned integer (n), 3 a bool (n).
 */
struct kl_part {
	int64_t kind;
	const char *p;
	int64_t n;
};

static int format_part(const struct kl_part *pt, char *buf, size_t size)
{
	switch (pt->kind) {
	case 1:
		return snprintf(buf, size, "%" PRId64, pt->n);
	case 2:
		return snprintf(buf, size, "%" PRIu64, (uint64_t)pt->n);
	default:
		return snprintf(buf, size, "%s", pt->n ? "true" : "false");
	}
}

/*
 * Append all the parts to String s in one go. The values were taken before
 * anything was appended, and a part may point into s itself (`append(&s,
 * s)`, or a str sliced from s), so growing s must not leave it dangling:
 * such parts are re-based onto the new buffer.
 */
void kl_string_append_parts(struct kl_dyn *s, const struct kl_part *parts,
			    int64_t count, const struct kl_loc *loc)
{
	int64_t total = 0;
	for (int64_t i = 0; i < count; i++) {
		char buf[24];
		int64_t n = parts[i].kind == 0 ? parts[i].n
					       : format_part(&parts[i], buf, sizeof buf);
		if (__builtin_add_overflow(total, n, &total))
			panic_msg("out of memory", loc);
	}
	if (total == 0)
		return;
	char *old = s->data;
	int64_t old_len = s->len;
	/* One more byte for the terminating NUL that snprintf writes. */
	dyn_reserve(s, total + 1, 1, loc, 1, 1);
	for (int64_t i = 0; i < count; i++) {
		const struct kl_part *pt = &parts[i];
		if (pt->kind != 0) {
			s->len += format_part(pt, s->data + s->len, 24);
			continue;
		}
		const char *p = pt->p;
		if (pt->n == 0)
			continue;
		if (old && p >= old && p < old + old_len)
			p = s->data + (p - old);
		memcpy(s->data + s->len, p, (size_t)pt->n);
		s->len += pt->n;
	}
}

/*
 * ---- printing any value (milestone P) -------------------------------------
 *
 * klc generates a function per type that prints values of it (src/lower/
 * print.rs), writing to a sink with the kl_put_* functions: file
 * descriptor fd through out() (fd 1 or 2; the UART on bare metal), which
 * never allocates, so printing stays allowed in handlers; or, when s isn't
 * null, appended to the String s (`format`), growing it (loc: where, for
 * "out of memory").
 */
struct kl_sink {
	int64_t fd;
	struct kl_dyn *s;
	const struct kl_loc *loc;
};

static void sink_put(const struct kl_sink *k, const char *p, int64_t n)
{
	if (!k->s) {
		out((int)k->fd, p, n);
		return;
	}
	if (n <= 0)
		return;
	dyn_reserve(k->s, n, 1, k->loc, 1, 1);
	memcpy(k->s->data + k->s->len, p, (size_t)n);
	k->s->len += n;
}

void kl_put_str(const struct kl_sink *k, const char *p, int64_t n)
{
	sink_put(k, p, n);
}

void kl_put_i64(const struct kl_sink *k, int64_t v)
{
	char b[24];
	sink_put(k, b, fmt_i64(b, v));
}

void kl_put_u64(const struct kl_sink *k, uint64_t v)
{
	char b[24];
	sink_put(k, b, fmt_u64(b, v));
}

void kl_put_bool(const struct kl_sink *k, int64_t b)
{
	if (b)
		sink_put(k, "true", 4);
	else
		sink_put(k, "false", 5);
}

/* A raw pointer: its address, "0x" and hex digits. */
void kl_put_hex(const struct kl_sink *k, uint64_t v)
{
	char b[24];
	sink_put(k, b, fmt_hex(b, v));
}

/*
 * A string inside another value, quoted as Kl writes it: `"`, `\`, newline,
 * tab and CR escaped as \", \\, \n, \t, \r, other control bytes (and DEL) as
 * \xNN; other bytes (UTF-8 text) as they are.
 */
void kl_put_quoted(const struct kl_sink *k, const char *p, int64_t n)
{
	sink_put(k, "\"", 1);
	int64_t run = 0;
	for (int64_t i = 0; i < n; i++) {
		unsigned char c = (unsigned char)p[i];
		char e[4];
		int en = 2;
		e[0] = '\\';
		switch (c) {
		case '"': e[1] = '"'; break;
		case '\\': e[1] = '\\'; break;
		case '\n': e[1] = 'n'; break;
		case '\t': e[1] = 't'; break;
		case '\r': e[1] = 'r'; break;
		default:
			if (c >= 0x20 && c != 0x7f)
				continue;
			e[1] = 'x';
			e[2] = "0123456789abcdef"[c >> 4];
			e[3] = "0123456789abcdef"[c & 15];
			en = 4;
		}
		sink_put(k, p + run, i - run);
		sink_put(k, e, en);
		run = i + 1;
	}
	sink_put(k, p + run, n - run);
	sink_put(k, "\"", 1);
}

#ifndef KL_BAREMETAL
/* An os.Error (milestone P's review, m3): its message, as `e.message()`
 * gives it; inside another value `os.Error("message")`. */
void kl_put_errno(const struct kl_sink *k, int64_t code, int64_t nested)
{
	const char *m = kl_os_strerror(code);
	if (!nested) {
		sink_put(k, m, (int64_t)strlen(m));
		return;
	}
	sink_put(k, "os.Error(", 9);
	kl_put_quoted(k, m, (int64_t)strlen(m));
	sink_put(k, ")", 1);
}
#endif

/*
 * ---- f64 as text (milestone N) ------------------------------------------------
 *
 * Printing (kl_put_f64: Rust's `{}` and `{:?}`), fixed places (kl_f64_fixed:
 * Rust's `{:.N}`, lib/fmt.kl), scientific notation (kl_f64_sci: Rust's
 * `{:e}` and `{:.Ne}`, milestone Q2) and parsing (kl_f64_parse: Rust's
 * `parse::<f64>()`, lib/text.kl), exact on every target and independent of
 * the C library's printf and strtod, with integers only (no floating point
 * here: on KlaussCPU every f64 operation would be a soft-float call).
 *
 * The method is a decimal of up to DEC_MAX digits, multiplied and divided by
 * powers of two digit by digit (Go's strconv "decimal", the slow path of its
 * atof and of its ftoa before Ryu). An f64 is mant * 2^exp exactly, at most
 * 767 significant digits, so its decimal is exact; parsing keeps the first
 * DEC_MAX digits and a flag for any non-zero digit dropped, which decides a
 * tie the way the full number would. Shortest printing (roundShortest) finds
 * the fewest digits that lie strictly (or, for an even mantissa, inclusively)
 * between the halfway points to the neighbouring f64s, and of those the
 * closest, a tie up: what Rust (Grisu with Dragon4's fallback) prints. Nothing is
 * allocated, so handlers may print (about 3.5 KiB of stack for kl_put_f64
 * and kl_f64_sci: three decimals and dec_lshift's buffer; under 2 KiB for
 * kl_f64_fixed, kl_f64_scaled and kl_f64_parse).
 */
#define DEC_MAX 800

struct kl_dec {
	int nd;    /* digits used */
	int dp;    /* the decimal point: value = 0.d[0]d[1]... * 10^dp */
	int trunc; /* non-zero digits were dropped after d[nd-1] */
	uint8_t d[DEC_MAX]; /* digits 0..9, most significant first */
};

static void dec_trim(struct kl_dec *a)
{
	while (a->nd > 0 && a->d[a->nd - 1] == 0)
		a->nd--;
	if (a->nd == 0)
		a->dp = 0;
}

static void dec_assign(struct kl_dec *a, uint64_t v)
{
	uint8_t b[24];
	int n = 0;
	while (v) {
		b[n++] = (uint8_t)(v % 10);
		v /= 10;
	}
	a->nd = 0;
	a->trunc = 0;
	while (n > 0)
		a->d[a->nd++] = b[--n];
	a->dp = a->nd;
	dec_trim(a);
}

/* Shift right by k bits (divide by 2^k), k <= 56. */
static void dec_rshift(struct kl_dec *a, int k)
{
	int r = 0, w = 0;
	uint64_t n = 0;
	for (; (n >> k) == 0; r++) {
		if (r >= a->nd) {
			if (n == 0) {
				a->nd = 0;
				return;
			}
			while ((n >> k) == 0) {
				n *= 10;
				r++;
			}
			break;
		}
		n = n * 10 + a->d[r];
	}
	a->dp -= r - 1;
	uint64_t mask = ((uint64_t)1 << k) - 1;
	for (; r < a->nd; r++) {
		uint64_t c = a->d[r];
		a->d[w++] = (uint8_t)(n >> k);
		n &= mask;
		n = n * 10 + c;
	}
	while (n > 0) {
		uint64_t dig = n >> k;
		n &= mask;
		if (w < DEC_MAX)
			a->d[w++] = (uint8_t)dig;
		else if (dig > 0)
			a->trunc = 1;
		n *= 10;
	}
	a->nd = w;
	dec_trim(a);
}

/* Shift left by k bits (multiply by 2^k), k <= 56: from the last digit. */
static void dec_lshift(struct kl_dec *a, int k)
{
	uint8_t t[DEC_MAX + 24];
	int w = (int)sizeof t;
	uint64_t carry = 0;
	for (int r = a->nd - 1; r >= 0; r--) {
		uint64_t n = ((uint64_t)a->d[r] << k) + carry;
		t[--w] = (uint8_t)(n % 10);
		carry = n / 10;
	}
	while (carry) {
		t[--w] = (uint8_t)(carry % 10);
		carry /= 10;
	}
	int len = (int)sizeof t - w;
	a->dp += len - a->nd;
	if (len > DEC_MAX) {
		for (int i = DEC_MAX; i < len; i++)
			if (t[w + i])
				a->trunc = 1;
		len = DEC_MAX;
	}
	memcpy(a->d, t + w, (size_t)len);
	a->nd = len;
	dec_trim(a);
}

/* Multiply by 2^k (k may be negative). */
static void dec_shift(struct kl_dec *a, int k)
{
	if (a->nd == 0)
		return;
	for (; k > 56; k -= 56)
		dec_lshift(a, 56);
	for (; k < -56; k += 56)
		dec_rshift(a, 56);
	if (k > 0)
		dec_lshift(a, k);
	else if (k < 0)
		dec_rshift(a, -k);
}

/* Is rounding to nd digits up? To nearest; a tie to even, unless digits
 * were dropped (then it is above the tie). */
static int dec_round_up_at(const struct kl_dec *a, int nd)
{
	if (nd < 0 || nd >= a->nd)
		return 0;
	if (a->d[nd] == 5 && nd + 1 == a->nd) {
		if (a->trunc)
			return 1;
		return nd > 0 && (a->d[nd - 1] & 1);
	}
	return a->d[nd] >= 5;
}

static void dec_round_down(struct kl_dec *a, int nd)
{
	if (nd < 0 || nd >= a->nd)
		return;
	a->nd = nd;
	dec_trim(a);
}

static void dec_round_up(struct kl_dec *a, int nd)
{
	if (nd < 0 || nd >= a->nd)
		return;
	for (int i = nd - 1; i >= 0; i--) {
		if (a->d[i] < 9) {
			a->d[i]++;
			a->nd = i + 1;
			return;
		}
	}
	/* All nines: 10^dp. */
	a->d[0] = 1;
	a->nd = 1;
	a->dp++;
}

static void dec_round(struct kl_dec *a, int nd)
{
	if (dec_round_up_at(a, nd))
		dec_round_up(a, nd);
	else
		dec_round_down(a, nd);
}

/* An f64's parts: mantissa with the implicit bit, and the exponent of its
 * leading bit (Go's convention: the value is mant * 2^(exp - 52)). */
static void f64_parts(uint64_t bits, uint64_t *mant, int *exp)
{
	int e = (int)(bits >> 52 & 0x7ff);
	*mant = bits & 0xfffffffffffffULL;
	if (e == 0) {
		*exp = -1022;
	} else {
		*mant |= (uint64_t)1 << 52;
		*exp = e - 1023;
	}
}

/* The shortest digits of the finite, non-zero f64 mant * 2^(exp - 52) that
 * parse back to it (Go's roundShortest). */
static void dec_shortest(struct kl_dec *d, uint64_t mant, int exp)
{
	dec_assign(d, mant);
	dec_shift(d, exp - 52);
	const int minexp = -1022;
	/* Already shortest: the next shorter number is further away than the
	 * neighbours' halfway points. */
	if (exp > minexp && 332 * (d->dp - d->nd) >= 100 * (exp - 52))
		return;
	struct kl_dec upper, lower;
	dec_assign(&upper, mant * 2 + 1);
	dec_shift(&upper, exp - 52 - 1);
	uint64_t mantlo;
	int explo;
	if (mant > (uint64_t)1 << 52 || exp == minexp) {
		mantlo = mant - 1;
		explo = exp;
	} else {
		mantlo = mant * 2 - 1;
		explo = exp - 1;
	}
	dec_assign(&lower, mantlo * 2 + 1);
	dec_shift(&lower, explo - 52 - 1);
	/* A halfway point parses to this f64 only if its mantissa is even. */
	int inclusive = (mant & 1) == 0;
	int upperdelta = 0;
	for (int ui = 0;; ui++) {
		int mi = ui - upper.dp + d->dp;
		if (mi >= d->nd)
			break;
		int li = ui - upper.dp + lower.dp;
		int l = li >= 0 && li < lower.nd ? lower.d[li] : 0;
		int m = mi >= 0 ? d->d[mi] : 0;
		int u = ui < upper.nd ? upper.d[ui] : 0;
		int okdown = l != m || (inclusive && li + 1 == lower.nd);
		if (upperdelta == 0 && m + 1 < u)
			upperdelta = 2;
		else if (upperdelta == 0 && m != u)
			upperdelta = 1;
		else if (upperdelta == 1 && (m != 9 || u != 0))
			upperdelta = 2;
		int okup = upperdelta > 0 && (inclusive || upperdelta > 1 || ui + 1 < upper.nd);
		if (okdown && okup) {
			/* The nearer; a tie (exactly 5 after) up, as Rust's
			 * Grisu and Dragon4 do (Go's rounds it to even). */
			if (mi + 1 < d->nd && d->d[mi + 1] >= 5)
				dec_round_up(d, mi + 1);
			else
				dec_round_down(d, mi + 1);
			return;
		}
		if (okdown) {
			dec_round_down(d, mi + 1);
			return;
		}
		if (okup) {
			dec_round_up(d, mi + 1);
			return;
		}
	}
}

/* The digits d[from..to), zeros past nd. */
static void sink_digits(const struct kl_sink *k, const struct kl_dec *d, int from, int to)
{
	char b[32];
	int n = 0;
	for (int i = from; i < to; i++) {
		b[n++] = (char)('0' + (i >= 0 && i < d->nd ? d->d[i] : 0));
		if (n == (int)sizeof b) {
			sink_put(k, b, n);
			n = 0;
		}
	}
	sink_put(k, b, n);
}

/* A decimal written out without an exponent, with at least `frac` digits
 * after the point (none, and no point, for 0). */
static void sink_decimal(const struct kl_sink *k, const struct kl_dec *d, int frac)
{
	if (d->dp <= 0) {
		sink_put(k, "0", 1);
	} else {
		sink_digits(k, d, 0, d->dp);
	}
	int after = d->nd - d->dp; /* digits after the point */
	if (after < frac)
		after = frac;
	if (after > 0) {
		sink_put(k, ".", 1);
		sink_digits(k, d, d->dp, d->dp + after);
	}
}

/* NaN and the infinities, as Rust writes them; 0 for a finite f64. */
static int put_special(const struct kl_sink *k, uint64_t bits)
{
	if ((bits >> 52 & 0x7ff) != 0x7ff)
		return 0;
	if (bits & 0xfffffffffffffULL)
		sink_put(k, "NaN", 3); /* never a sign, as in Rust */
	else if (bits >> 63)
		sink_put(k, "-inf", 4);
	else
		sink_put(k, "inf", 3);
	return 1;
}

/* An f64 as Rust's `{}` prints it (`debug` 0): the shortest digits that
 * parse back to it, never an exponent (1, 0.1, 1e21 as 22 digits, -0); or
 * as its `{:?}` (`debug` 1, inside another value): with a fraction (1.0,
 * -0.0), and as d.ddde-N from below 1e-4 and from 1e16 (1e-7, 1.5e16). */
void kl_put_f64(const struct kl_sink *k, uint64_t bits, int64_t debug)
{
	if (put_special(k, bits))
		return;
	if (bits >> 63)
		sink_put(k, "-", 1);
	uint64_t mant;
	int exp;
	f64_parts(bits, &mant, &exp);
	if (mant == 0) {
		if (debug)
			sink_put(k, "0.0", 3);
		else
			sink_put(k, "0", 1);
		return;
	}
	struct kl_dec d;
	dec_shortest(&d, mant, exp);
	if (!debug || (d.dp >= -3 && d.dp <= 16)) {
		sink_decimal(k, &d, debug ? 1 : 0);
		return;
	}
	sink_digits(k, &d, 0, 1);
	if (d.nd > 1) {
		sink_put(k, ".", 1);
		sink_digits(k, &d, 1, d.nd);
	}
	char b[16];
	sink_put(k, "e", 1);
	sink_put(k, b, fmt_i64(b, (int64_t)d.dp - 1));
}

/* `bits` with `places` digits after the point, rounded to nearest (a tie,
 * exact in binary, to even), as Rust's `{:.N}`: right-aligned in `width`
 * characters with spaces; appended to the String `s`, or printed (stdout)
 * when s is null (lib/fmt.kl's `fixed`, `print_fixed`). */
void kl_f64_fixed(struct kl_dyn *s, double x, uint64_t places, int64_t width)
{
	uint64_t bits;
	memcpy(&bits, &x, sizeof bits);
	static const struct kl_loc where = {"lib/fmt.kl", 10, 0, 0};
	struct kl_sink k = {1, s, &where};
	if (places > 65535) /* lib/fmt.kl panics first, as Rust */
		places = 65535;
	struct kl_dec d;
	uint64_t mant;
	int exp;
	int special = (bits >> 52 & 0x7ff) == 0x7ff;
	f64_parts(bits, &mant, &exp);
	d.nd = 0;
	d.dp = 0;
	d.trunc = 0;
	if (!special && mant != 0) {
		dec_assign(&d, mant);
		dec_shift(&d, exp - 52);
		dec_round(&d, d.dp + (int)places);
	}
	/* The text's length, for the padding. */
	int64_t len;
	if (special)
		len = (bits & 0xfffffffffffffULL) ? 3 : 3 + (int64_t)(bits >> 63);
	else
		len = (int64_t)(bits >> 63) + (d.dp > 0 ? d.dp : 1) + (places ? 1 + (int64_t)places : 0);
	for (int64_t i = len; i < width; i++)
		sink_put(&k, " ", 1);
	if (put_special(&k, bits))
		return;
	if (bits >> 63)
		sink_put(&k, "-", 1);
	if (d.dp > 0)
		sink_digits(&k, &d, 0, d.dp);
	else
		sink_put(&k, "0", 1);
	if (places) {
		sink_put(&k, ".", 1);
		sink_digits(&k, &d, d.dp, d.dp + (int)places);
	}
}

/* `x` in scientific notation, as Rust's `{:e}` (places < 0: the shortest
 * digits that read back as x, as kl_put_f64 chooses them) and `{:.Ne}`
 * (places = N: N digits after the point, rounded to nearest from the exact
 * value, a tie to even, as kl_f64_fixed rounds): one digit before the
 * point, then `e` and the exponent, which has no `+` and no leading zeros
 * ("1e3", "1.5e-7", "1.23e3", "0e0", "-0.00e0"); NaN and the infinities as
 * `print` writes them. Right-aligned in `width` characters with spaces;
 * appended to the String s, or printed (stdout) when s is null (lib/fmt.kl's
 * `sci`, `sci_fixed` and their `print_` forms). */
void kl_f64_sci(struct kl_dyn *s, double x, int64_t places, int64_t width)
{
	uint64_t bits;
	memcpy(&bits, &x, sizeof bits);
	static const struct kl_loc where = {"lib/fmt.kl", 10, 0, 0};
	struct kl_sink k = {1, s, &where};
	if (places > 65535) /* lib/fmt.kl panics first, as Rust */
		places = 65535;
	struct kl_dec d;
	uint64_t mant;
	int exp;
	int special = (bits >> 52 & 0x7ff) == 0x7ff;
	f64_parts(bits, &mant, &exp);
	d.nd = 0;
	d.dp = 0;
	d.trunc = 0;
	if (!special && mant != 0) {
		if (places < 0) {
			dec_shortest(&d, mant, exp);
		} else {
			dec_assign(&d, mant);
			dec_shift(&d, exp - 52);
			dec_round(&d, 1 + (int)places);
		}
	}
	/* The digits after the point, and the exponent (0 for zero). */
	int frac = places >= 0 ? (int)places : (d.nd > 1 ? d.nd - 1 : 0);
	char eb[24];
	int en = fmt_i64(eb, d.nd > 0 ? (int64_t)d.dp - 1 : 0);
	/* The text's length, for the padding. */
	int64_t len;
	if (special)
		len = (bits & 0xfffffffffffffULL) ? 3 : 3 + (int64_t)(bits >> 63);
	else
		len = (int64_t)(bits >> 63) + 1 + (frac ? 1 + (int64_t)frac : 0) + 1 + en;
	for (int64_t i = len; i < width; i++)
		sink_put(&k, " ", 1);
	if (put_special(&k, bits))
		return;
	if (bits >> 63)
		sink_put(&k, "-", 1);
	sink_digits(&k, &d, 0, 1);
	if (frac) {
		sink_put(&k, ".", 1);
		sink_digits(&k, &d, 1, 1 + frac);
	}
	sink_put(&k, "e", 1);
	sink_put(&k, eb, en);
}

/* |x| rounded to `places` decimals as kl_f64_fixed rounds it (to nearest
 * from its exact value, a tie to even), times 10^places: the digits
 * kl_f64_fixed writes, as an integer. UINT64_MAX for NaN, the infinities
 * and anything of more than 18 digits (lib/display.kl's `float`, which
 * takes the sign from x: "-0.0" as kl_f64_fixed writes it). */
uint64_t kl_f64_scaled(double x, uint64_t places)
{
	uint64_t bits;
	memcpy(&bits, &x, sizeof bits);
	if ((bits >> 52 & 0x7ff) == 0x7ff || places > 18)
		return UINT64_MAX;
	uint64_t mant;
	int exp;
	f64_parts(bits, &mant, &exp);
	if (mant == 0)
		return 0;
	struct kl_dec d;
	dec_assign(&d, mant);
	dec_shift(&d, exp - 52);
	dec_round(&d, d.dp + (int)places);
	int n = d.dp + (int)places; /* the digits before the point and `places` after it */
	if (n > 18)
		return UINT64_MAX;
	uint64_t v = 0;
	for (int i = 0; i < n; i++)
		v = v * 10 + (i < d.nd ? d.d[i] : 0);
	return v;
}

/* Case-insensitive: do the n bytes at p spell `word` (lower case)? */
static int same_word(const uint8_t *p, int64_t n, const char *word)
{
	int64_t i = 0;
	for (; i < n && word[i]; i++)
		if ((p[i] | 0x20) != (uint8_t)word[i])
			return 0;
	return i == n && !word[i];
}

/* Parse the n bytes at p as Rust's `parse::<f64>()` does: an optional sign,
 * then `inf`, `infinity` or `nan` (any case), or digits with an optional
 * `.` (digits on at least one side) and an optional exponent (`e` or `E`,
 * an optional sign, digits). Nothing else: no spaces, `_` or hex. Rounded
 * to nearest, a tie to even; too large is infinity, too small zero. The
 * bits in *out; 0, or 1 for an empty text, 2 for anything else invalid. */
int64_t kl_f64_parse(const uint8_t *p, int64_t n, uint64_t *out)
{
	if (n == 0)
		return 1;
	int64_t i = 0;
	uint64_t sign = 0;
	if (p[0] == '+' || p[0] == '-') {
		sign = p[0] == '-' ? (uint64_t)1 << 63 : 0;
		i = 1;
	}
	if (same_word(p + i, n - i, "inf") || same_word(p + i, n - i, "infinity")) {
		*out = sign | 0x7ff0000000000000ULL;
		return 0;
	}
	if (same_word(p + i, n - i, "nan")) {
		*out = sign | 0x7ff8000000000000ULL;
		return 0;
	}
	struct kl_dec d;
	d.nd = 0;
	d.dp = 0;
	d.trunc = 0;
	int digits = 0, point = 0;
	for (; i < n; i++) {
		uint8_t c = p[i];
		if (c == '.') {
			if (point)
				return 2;
			point = 1;
			continue;
		}
		if (c < '0' || c > '9')
			break;
		digits = 1;
		if (c == '0' && d.nd == 0) {
			/* A leading zero: after the point, it moves the point. */
			if (point)
				d.dp--;
			continue;
		}
		if (d.nd < DEC_MAX)
			d.d[d.nd++] = (uint8_t)(c - '0');
		else if (c != '0')
			d.trunc = 1;
		if (!point)
			d.dp++;
	}
	if (!digits)
		return 2;
	/* d.dp counts the integer digits after leading zeros (dropped ones
	 * too), less a leading zero after the point. */
	if (i < n) {
		if (p[i] != 'e' && p[i] != 'E')
			return 2;
		i++;
		int neg = 0;
		if (i < n && (p[i] == '+' || p[i] == '-')) {
			neg = p[i] == '-';
			i++;
		}
		if (i == n)
			return 2;
		int64_t e = 0;
		for (; i < n; i++) {
			if (p[i] < '0' || p[i] > '9')
				return 2;
			if (e < 100000)
				e = e * 10 + (p[i] - '0');
		}
		if (d.nd > 0)
			d.dp += (int)(neg ? -e : e);
	}
	dec_trim(&d);
	uint64_t bits = sign;
	if (d.nd == 0) {
		*out = bits;
		return 0;
	}
	if (d.dp > 310) {
		*out = bits | 0x7ff0000000000000ULL;
		return 0;
	}
	if (d.dp < -330) {
		*out = bits;
		return 0;
	}
	/* Go's decimal.floatBits: scale into [0.5, 1) by powers of two. */
	static const uint8_t powtab[9] = {1, 3, 6, 9, 13, 16, 19, 23, 26};
	int exp = 0;
	while (d.dp > 0) {
		int s = d.dp >= 9 ? 27 : powtab[d.dp];
		dec_shift(&d, -s);
		exp += s;
	}
	while (d.dp < 0 || (d.dp == 0 && d.d[0] < 5)) {
		int s = -d.dp >= 9 ? 27 : powtab[-d.dp];
		dec_shift(&d, s);
		exp -= s;
	}
	exp--; /* [0.5, 1) as [1, 2) */
	if (exp < -1022) {
		int s = -1022 - exp;
		dec_shift(&d, -s);
		exp += s;
	}
	if (exp > 1023) {
		*out = bits | 0x7ff0000000000000ULL;
		return 0;
	}
	dec_shift(&d, 53);
	/* The rounded integer: at most 2^53, so d.dp <= 16. */
	uint64_t mant = 0;
	int j = 0;
	for (; j < d.dp && j < d.nd; j++)
		mant = mant * 10 + d.d[j];
	for (; j < d.dp; j++)
		mant *= 10;
	if (dec_round_up_at(&d, d.dp))
		mant++;
	if (mant == (uint64_t)2 << 52) {
		mant >>= 1;
		exp++;
		if (exp > 1023) {
			*out = bits | 0x7ff0000000000000ULL;
			return 0;
		}
	}
	if ((mant & ((uint64_t)1 << 52)) == 0)
		exp = -1023; /* subnormal */
	*out = bits | (mant & 0xfffffffffffffULL) | (uint64_t)(exp + 1023) << 52;
	return 0;
}

/*
 * ---- the test program of `klc test` (milestone P) ---------------------------
 *
 * Its entry runs one test, by index: under Linux from the environment
 * variable KLC_TEST (so the program's own arguments stay its own), on bare
 * metal from a line typed on the UART (klausscc --uart-in). -1 if none.
 */
#ifdef KL_BAREMETAL
#define UART_RX (*(volatile uint64_t *)0xF0010008u)
#define UART_RX_EMPTY 2u
#endif

int64_t kl_test_index(void)
{
	int64_t n = -1;
	kl_test_mode = 1;
#ifdef KL_BAREMETAL
	for (;;) {
		while (UART_STATUS & UART_RX_EMPTY)
			;
		unsigned c = (unsigned)(UART_RX & 0xff);
		if (c == '\r' || c == '\n') {
			if (n >= 0)
				break;
			continue;
		}
		if (c < '0' || c > '9' || n > 100000000)
			return -1;
		n = (n < 0 ? 0 : n * 10) + (int64_t)(c - '0');
	}
#else
	const char *s = getenv("KLC_TEST");
	if (!s || !*s)
		return -1;
	for (n = 0; *s; s++) {
		/* (no more than nine digits: no overflow) */
		if (*s < '0' || *s > '9' || n > 100000000)
			return -1;
		n = n * 10 + (*s - '0');
	}
#endif
	return n;
}

/* The test returned (milestone P's review, M2): klc test counts a test as
 * passed only after this line, so a test that exits before its end (with
 * any status) fails. On stderr, or the UART on bare metal. */
void kl_test_passed(void)
{
	flush_stdout();
	out_str(2, "\001klc test: passed\n");
}

_Noreturn void kl_test_none(int64_t n)
{
	flush_stdout();
	if (n < 0) {
		out_str(2, "this is a test program: `klc test FILE.kl` builds and runs it\n");
	} else {
		out_str(2, "this test program has no test ");
		out_i64(2, n);
		out_str(2, "\n");
	}
	kl_exit(2);
}

/* ---- device registers ----------------------------------------------- */

#if defined(KL_MMIO_LINUX)
/*
 * The board's Linux: every access is an ioctl on /dev/klausscpu-mmio
 * (klausscpu-runtime linux/arch/klausscpu/include/uapi/asm/klausscpu-mmio.h,
 * copied here). The device is opened once, read-write, on first use.
 * open, ioctl and the messages (out) are async-signal-safe, so an `every`
 * body may use registers; if it opens the device while the main program
 * is opening it too, one descriptor is left over, which does no harm.
 */
#include <fcntl.h>
#include <sys/ioctl.h>

struct klmmio_access {
	uint64_t addr;
	uint64_t value;
};

#define KLMMIO_DEVICE "/dev/klausscpu-mmio"
#define KLMMIO_READ _IOWR(0xC1, 0, struct klmmio_access)
#define KLMMIO_WRITE _IOW(0xC1, 1, struct klmmio_access)

static volatile int mmio_fd = -1;

/* strerror isn't async-signal-safe: the errors an open or ioctl of the
 * driver can give, else the number. */
static void out_errno(int e)
{
	switch (e) {
	case ENOENT: out_str(2, "no such file or directory"); break;
	case EACCES: out_str(2, "permission denied"); break;
	case EPERM: out_str(2, "operation not permitted"); break;
	case ENODEV: out_str(2, "no such device"); break;
	case ENXIO: out_str(2, "no such device or address"); break;
	case EINVAL: out_str(2, "invalid argument"); break;
	case EFAULT: out_str(2, "bad address"); break;
	case EBADF: out_str(2, "bad file descriptor"); break;
	case ENOTTY: out_str(2, "inappropriate ioctl for device"); break;
	case EMFILE: out_str(2, "too many open files"); break;
	case EINTR: out_str(2, "interrupted system call"); break;
	case ETIMEDOUT: out_str(2, "timed out"); break;
	default: out_str(2, "error "); out_i64(2, e); break;
	}
}

/* "can't VERB NAME (ADDR): " and the reason (`why`, or errno `e`). */
_Noreturn static void mmio_fail(const char *verb, uint64_t addr, const char *name,
				int64_t name_len, const char *why, int e,
				const struct kl_loc *loc)
{
	char b[24];
	panic_head(loc);
	out_str(2, "can't ");
	out_str(2, verb);
	out_str(2, " ");
	out(2, name, name_len);
	out_str(2, " (");
	out(2, b, fmt_hex(b, addr));
	out_str(2, "): ");
	if (why) {
		out_str(2, why);
	} else {
		out_str(2, KLMMIO_DEVICE ": ");
		out_errno(e);
	}
	out_str(2, "\n");
	panic_exit();
}

static void mmio_open(const char *verb, uint64_t addr, const char *name,
		      int64_t name_len, const struct kl_loc *loc)
{
	if (mmio_fd >= 0)
		return;
	int fd = open(KLMMIO_DEVICE, O_RDWR | O_CLOEXEC);
	if (fd >= 0) {
		mmio_fd = fd;
		return;
	}
	int e = errno;
	const char *why = NULL;
	if (e == ENOENT || e == ENODEV || e == ENXIO)
		why = "there is no " KLMMIO_DEVICE
		      " (hardware access needs the board's Linux with the klausscpu-mmio driver)";
	else if (e == EACCES || e == EPERM)
		why = KLMMIO_DEVICE ": permission denied (hardware access needs root)";
	mmio_fail(verb, addr, name, name_len, why, e, loc);
}

static void mmio_error(const char *verb, uint64_t addr, const char *name,
		       int64_t name_len, const struct kl_loc *loc)
{
	int e = errno;
	mmio_fail(verb, addr, name, name_len,
		  e == EPERM ? "the klausscpu-mmio driver doesn't allow it" : NULL, e, loc);
}

uint64_t kl_mmio_read(uint64_t addr, const char *name, int64_t name_len,
		      const struct kl_loc *loc)
{
	mmio_open("read", addr, name, name_len, loc);
	int e = errno;
	struct klmmio_access a = { addr, 0 };
	if (ioctl(mmio_fd, KLMMIO_READ, &a) != 0)
		mmio_error("read", addr, name, name_len, loc);
	errno = e;
	return a.value;
}

void kl_mmio_write(uint64_t addr, uint64_t value, const char *name,
		   int64_t name_len, const struct kl_loc *loc)
{
	mmio_open("write", addr, name, name_len, loc);
	int e = errno;
	struct klmmio_access a = { addr, value };
	if (ioctl(mmio_fd, KLMMIO_WRITE, &a) != 0)
		mmio_error("write", addr, name, name_len, loc);
	errno = e;
}

/*
 * `wait change` (see "waiting for a register to change" below): one
 * KLMMIO_WAIT, which samples the register in the kernel about every 10 ms
 * and returns 0 when it changes, else the errno (ETIMEDOUT, EINTR on a
 * signal, ENOTTY from a kernel without the call, EPERM for a register the
 * driver can't wait for). value gets the last sample.
 */
struct klmmio_wait {
	uint64_t addr;
	uint64_t mask;
	uint64_t old;
	uint32_t timeout_ms;
	uint32_t flags;
	uint64_t value;
};

#define KLMMIO_WAIT _IOWR(0xC1, 3, struct klmmio_wait)

/* An older kernel without KLMMIO_WAIT (ENOTTY): poll from then on. */
static volatile sig_atomic_t wait_unsupported;

static int wait_call(uint64_t addr, uint64_t mask, uint64_t old, uint32_t ms,
		     uint64_t *value, const char *name, int64_t name_len,
		     const struct kl_loc *loc)
{
	if (wait_unsupported)
		return ENOTTY;
	mmio_open("wait for", addr, name, name_len, loc);
	struct klmmio_wait w = { addr, mask, old, ms, 0, 0 };
	int r = ioctl(mmio_fd, KLMMIO_WAIT, &w) == 0 ? 0 : errno;
	*value = w.value;
	if (r == ENOTTY)
		wait_unsupported = 1;
	return r;
}

/* One read for the polling fallback. */
static uint64_t wait_read(uint64_t addr, const char *name, int64_t name_len,
			  const struct kl_loc *loc)
{
	mmio_open("read", addr, name, name_len, loc);
	struct klmmio_access a = { addr, 0 };
	if (ioctl(mmio_fd, KLMMIO_READ, &a) != 0)
		mmio_error("read", addr, name, name_len, loc);
	return a.value;
}

_Noreturn static void wait_fail(int e, uint64_t addr, const char *name,
				int64_t name_len, const struct kl_loc *loc)
{
	mmio_fail("wait for", addr, name, name_len, NULL, e, loc);
}

#elif defined(KL_MMIO_MOCK)
/*
 * The mock, for tests on the PC: a register file in memory, all zero, and
 * a log of every access, one line each,
 *     write Board.leds @0xf0040000 = 0x5a5a
 *     read  Board.switches @0xf0040008 -> 0x0
 * to the file named by KL_MMIO_LOG, or else to stderr after "mmio: ".
 * KL_MMIO_MOCK="ADDR=VALUE,..." sets registers' initial values (the
 * switches, say), "ADDR@N=VALUE" a value from the register's N+1th read
 * on, "uart=HEX" bytes typed into the UART (two hex digits each).
 *
 * Device behaviour (milestone H), modelled on klausscc's (src/emu/mmio.rs)
 * for the registers programs wait on; a register KL_MMIO_MOCK names stays
 * a plain register of the file, as before (and naming RX_DATA keeps STATUS
 * plain too, so a script that types through RX_DATA works as before):
 * - time: every register access is 100 cycles of mock time (a microsecond
 *   on the board). CLOCK_MS (0xf00f0040), once the program has used the
 *   UART's registers, is the mock time's milliseconds (klausscc's cycles /
 *   CYCLES_PER_MS); before that, as before milestone H (so a delay loop's
 *   log stays short), each read returns the register's value, adds 1 to
 *   it, and is a millisecond of mock time.
 * - the timer: TIMER_COUNT (0xf00f0038) counts the mock time from the last
 *   TIMER_PERIOD (0xf00f0030) write (32 bits; 0xfffff, about 10.5 ms, until
 *   the first, as on the board); when it passes the period it starts
 *   from 0 again and sets the timer's bit of INT_PENDING (0xf00f0008),
 *   which stays set: the mock runs no handlers (bare metal's dispatch
 *   clears it). INT_PENDING and TIMER_COUNT ignore writes.
 * - the UART: a TX_DATA write (0xf0010000) goes to standard output, as on
 *   bare metal everything goes to the UART, and makes the transmitter busy
 *   (STATUS bit 0) for 334 cycles; a write while it is busy is dropped and
 *   logged ("drop"); TX_DATA reads 0. Standard output is the UART's on
 *   bare metal, so each byte the runtime writes there waits for the
 *   transmitter (mock time) and makes it busy too. The bytes typed
 *   (uart=) move into the 16-byte RX FIFO one every 2000 cycles while it
 *   has room (klausscc's --uart-in, one every 2000 instructions); RX_DATA
 *   (0xf0010008) pops one, 0 when the FIFO is empty; STATUS bit 1 says it
 *   is, bit 2 that it is full.
 * - the cache controller: CACHE_STATUS (0xf0050010) reads 0 (no walk is
 *   ever running) and the geometry registers what the board's do.
 * - the CPU's system registers (lib/cpu.kl): a file of them, CYCLE the
 *   mock time; WAIT runs the mock time to the timer's next expiry (and
 *   stops the program when the timer can't interrupt: INT_MASK bit 0 or
 *   INT_VEC0 is 0, and no `every` runs), DELAY by its cycles (the low 32
 *   bits of its units, × 8192), DCBZ zeroes the 32 bytes (of the PC's
 *   memory).
 * Not modelled (klausscc's differ): STATUS reads what was last written
 * (not DI), and ICACHE_INFO and L2_INFO are the current board's.
 *
 * A test that uses the `mock` library has a clock that also runs the
 * handlers and the waits ("a test's clock", KL_MOCK_TEST, at the end).
 *
 * Once an `every` timer runs, an access blocks SIGALRM while it changes
 * the register file and writes the log line (with write(2)), so an access
 * from the `every` body can't come in the middle of one from the main
 * program.
 */
#include <fcntl.h>

#define MOCK_REGS 512
static struct {
	uint64_t addr;
	uint64_t value;
	uint64_t reads; /* reads so far (wait samples included) */
	int set;        /* KL_MMIO_MOCK named it: a plain register */
} mock_regs[MOCK_REGS];

/* Mock time, in cycles (100 MHz): each access is MOCK_ACCESS of them. */
#define MOCK_ACCESS 100u
#define MOCK_MS 100000u
static uint64_t mock_cycles;

/* The timer (TIMER_PERIOD, TIMER_COUNT, INT_PENDING bit 0). */
#define MOCK_INT_PENDING 0xf00f0008u
#define MOCK_TIMER_PERIOD 0xf00f0030u
#define MOCK_TIMER_COUNT 0xf00f0038u
#define MOCK_CLOCK_MS 0xf00f0040u
/* TIMER_PERIOD's reset value, klausscc's TIMER_PERIOD_RESET and the RTL's:
 * about 10.5 ms. */
#define MOCK_TIMER_PERIOD_RESET 0xfffffu
static uint64_t mock_timer_period = MOCK_TIMER_PERIOD_RESET, mock_timer_count;
static int mock_timer_pending;

/* The UART. */
#define MOCK_UART_TX 0xf0010000u
#define MOCK_UART_RX 0xf0010008u
#define MOCK_UART_STATUS 0xf0010010u
#define MOCK_UART_FIFO 16u
#define MOCK_UART_BYTE_CYCLES 334u /* klausscc UART_CYCLES_PER_STORE */
/* What was typed (uart=): mock_rx_n bytes, the first mock_rx_in of them
 * moved into the FIFO, the first mock_rx_at read. The next moves in at
 * mock time mock_rx_due, when the FIFO has room: one byte every
 * MOCK_RX_GAP cycles, as klausscc's --uart-in (UART_SCRIPT_GAP). */
#define MOCK_RX_GAP 2000u
static uint8_t *mock_rx;
static size_t mock_rx_n, mock_rx_in, mock_rx_at;
static uint64_t mock_rx_due = MOCK_RX_GAP;
static uint64_t mock_tx_free; /* the mock time the transmitter is free */
/* The program has used the modelled UART's registers: from then on
 * CLOCK_MS is the mock time's milliseconds, as klausscc's. */
static int mock_uart_used;

/* The cache controller. */
#define MOCK_CACHE_STATUS 0xf0050010u
#define MOCK_CACHE_INFO 0xf0050008u
#define MOCK_ICACHE_INFO 0xf0050018u
#define MOCK_L2_INFO 0xf0050020u

#ifdef KL_MOCK_TEST
static void mt_advance(uint64_t cycles);
static void mt_at(const struct kl_loc *loc);
static int mt_watching(void);
static uint64_t mt_look(uint64_t addr);
static void mt_wrote(uint64_t addr, uint64_t v, const char *name, int64_t name_len);
static void mt_send(char c);
static uint64_t mt_lost_sent;
static void mt_receive(void);
static void mt_stdout(const char *p, int64_t n);
static int64_t mt_reg_wait(uint64_t addr, uint64_t mask, uint64_t old, uint64_t ms,
			   uint64_t *value, const char *name, int64_t name_len,
			   const struct kl_loc *loc);
static void mt_live(const char *what);
static int mt_cpu_wait(void);
#endif

/* Mock time passes: the timer counts, and sets its pending bit when it
 * passes its period (klausscc's Cpu::tick). */
static void mock_advance(uint64_t cycles)
{
#ifdef KL_MOCK_TEST
	if (mt_on) {
		mt_advance(cycles);
		return;
	}
#endif
	mock_cycles += cycles;
	uint64_t count = mock_timer_count + cycles;
	if (count > mock_timer_period) {
		mock_timer_count = 0;
		mock_timer_pending = 1;
	} else {
		mock_timer_count = count;
	}
}
static int mock_n;
static int mock_fd = 2;
static const char *mock_prefix = "";

/* KL_MMIO_MOCK's ADDR@N=VALUE: after N reads of ADDR, it reads VALUE. */
#define MOCK_SCRIPT 64
static struct {
	uint64_t addr;
	uint64_t after;
	uint64_t value;
	int done;
} mock_script[MOCK_SCRIPT];
static int mock_script_n;
/* KL_MMIO_MOCK's wait=enotty / wait=eperm: KLMMIO_WAIT fails so (an older
 * kernel, a register the driver can't wait for), and the runtime polls. */
static int mock_wait_errno;

_Noreturn static void mock_die(const char *msg)
{
	flush_stdout();
	out_str(2, msg);
	kl_exit(102);
}

static int mock_index(uint64_t addr)
{
	for (int i = 0; i < mock_n; i++)
		if (mock_regs[i].addr == addr)
			return i;
	if (mock_n == MOCK_REGS)
		mock_die("kl mmio mock: more than 512 registers\n");
	mock_regs[mock_n].addr = addr;
	mock_regs[mock_n].value = 0;
	mock_regs[mock_n].reads = 0;
	mock_regs[mock_n].set = 0;
	return mock_n++;
}

/* Did KL_MMIO_MOCK name the register at addr (a plain register)? */
static int mock_named(uint64_t addr)
{
	for (int i = 0; i < mock_n; i++)
		if (mock_regs[i].addr == addr)
			return mock_regs[i].set;
	return 0;
}

/* `wait N ms`: mock time passes with the real time (CLOCK_MS too while it
 * counts its reads, mock_sample). */
static void mock_pass(int64_t ms)
{
#ifdef KL_MOCK_TEST
	/* (kl_wait_time's own loop moves this clock.) */
	if (mt_on)
		return;
#endif
	int64_t on = kl_irq_disable();
	mock_advance((uint64_t)ms * MOCK_MS);
	if (!mock_named(MOCK_CLOCK_MS))
		mock_regs[mock_index(MOCK_CLOCK_MS)].value += (uint64_t)ms;
	kl_irq_restore(on);
}

/* Typed bytes move into the RX FIFO as mock time passes: one every
 * MOCK_RX_GAP cycles while it has room (16 bytes). */
static void mock_rx_pump(void)
{
#ifdef KL_MOCK_TEST
	if (mt_on) {
		mt_receive();
		return;
	}
#endif
	while (mock_rx_in < mock_rx_n && mock_rx_in - mock_rx_at < MOCK_UART_FIFO &&
	       mock_cycles >= mock_rx_due) {
		mock_rx_in++;
		mock_rx_due += MOCK_RX_GAP;
	}
}

/* What a modelled register reads now, or 0 and *plain = 1 for one that is
 * a plain register (not modelled, or named by KL_MMIO_MOCK). */
static uint64_t mock_model_read(int i, uint64_t addr, int *plain)
{
	*plain = 0;
	if (mock_regs[i].set) {
		*plain = 1;
		return 0;
	}
	switch (addr) {
	case MOCK_TIMER_PERIOD:
		return mock_timer_period; /* 32 bits */
	case MOCK_TIMER_COUNT:
		return mock_timer_count;
	case MOCK_INT_PENDING:
		return (uint64_t)mock_timer_pending;
	case MOCK_UART_TX:
		mock_uart_used = 1;
		return 0; /* write-only: reads 0, as klausscc's */
	case MOCK_UART_RX:
		mock_uart_used = 1;
		mock_rx_pump();
		if (mock_rx_at < mock_rx_in) {
			/* A full FIFO's room lets the next byte in at once. */
			if (mock_rx_in - mock_rx_at == MOCK_UART_FIFO && mock_rx_due < mock_cycles)
				mock_rx_due = mock_cycles;
			return mock_rx[mock_rx_at++];
		}
		return 0;
	case MOCK_UART_STATUS: {
		/* A script that types through RX_DATA (as before milestone H)
		 * gets STATUS plain too: 0, "a byte is always there". */
		if (mock_named(MOCK_UART_RX)) {
			*plain = 1;
			return 0;
		}
		mock_uart_used = 1;
		mock_rx_pump();
		size_t left = mock_rx_in - mock_rx_at;
		return (uint64_t)(mock_cycles < mock_tx_free) | (uint64_t)(left == 0) << 1 |
		       (uint64_t)(left >= MOCK_UART_FIFO) << 2;
	}
	case MOCK_CACHE_STATUS:
		return 0;
	case MOCK_CACHE_INFO:
		return 0x0001000020040002u; /* 2 ways, 1024 sets, 32 B lines, 64 KiB */
	case MOCK_ICACHE_INFO:
		return 0x0001000020080001u;
	case MOCK_L2_INFO:
		return 0x0002000040020004u;
	}
	*plain = 1;
	return 0;
}

static uint64_t *mock_reg(uint64_t addr)
{
	return &mock_regs[mock_index(addr)].value;
}

/* One read: the script's changes that are due, then the value (a
 * modelled register's, else the file's). CLOCK_MS then adds 1, and is a
 * millisecond of mock time. Called with SIGALRM blocked. */
static uint64_t mock_sample(uint64_t addr)
{
	int i = mock_index(addr);
	for (int k = 0; k < mock_script_n; k++)
		if (!mock_script[k].done && mock_script[k].addr == addr &&
		    mock_script[k].after <= mock_regs[i].reads) {
			mock_regs[i].value = mock_script[k].value;
			mock_script[k].done = 1;
		}
	int plain;
	uint64_t v = mock_model_read(i, addr, &plain);
	if (plain)
		v = mock_regs[i].value;
	mock_regs[i].reads++;
	if (addr == MOCK_CLOCK_MS) {
		if (!mock_regs[i].set && mock_uart_used) {
			/* The mock time's milliseconds (klausscc's cycles /
			 * CYCLES_PER_MS), the read an ordinary access: a UART
			 * byte's 334 cycles show as on the board. */
			v = mock_cycles / MOCK_MS;
			mock_regs[i].value = v;
		} else {
			/* As before milestone H: each read a millisecond, so a
			 * delay loop's log stays short. (The value never passes
			 * the mock time's milliseconds.) */
			mock_regs[i].value += 1;
			mock_advance(MOCK_MS);
		}
	}
	mock_advance(MOCK_ACCESS);
	return v;
}

/* Standard output, which is the UART's on bare metal: each byte (a newline
 * two, CR LF) waits for the transmitter and makes it busy, as bare metal's
 * uart_byte. Not while KL_MMIO_MOCK names TX_DATA (a plain register). */
static void mock_stdout(const char *p, int64_t n)
{
	if (mock_named(MOCK_UART_TX))
		return;
#ifdef KL_MOCK_TEST
	if (mt_on) {
		mt_stdout(p, n);
		return;
	}
#endif
	int64_t on = kl_irq_disable();
	for (int64_t k = 0; k < n; k++)
		for (int b = p[k] == '\n' ? 2 : 1; b > 0; b--) {
			if (mock_cycles < mock_tx_free)
				mock_advance(mock_tx_free - mock_cycles);
			mock_tx_free = mock_cycles + MOCK_UART_BYTE_CYCLES;
		}
	kl_irq_restore(on);
}

/* Two hex digits a byte: KL_MMIO_MOCK's uart=. A second uart= types its
 * bytes after the first's. */
static void mock_uart_in(const char *v, size_t n)
{
	if (n % 2)
		mock_die("kl mmio mock: bad KL_MMIO_MOCK uart= (want two hex digits a byte)\n");
	uint8_t *rx = realloc(mock_rx, mock_rx_n + n / 2 + 1);
	if (!rx)
		mock_die("kl mmio mock: out of memory\n");
	mock_rx = rx;
	for (size_t k = 0; k < n; k += 2) {
		unsigned b = 0;
		for (int j = 0; j < 2; j++) {
			char c = v[k + j];
			unsigned d = c >= '0' && c <= '9' ? (unsigned)(c - '0') : c >= 'a' && c <= 'f' ? (unsigned)(c - 'a' + 10) : c >= 'A' && c <= 'F' ? (unsigned)(c - 'A' + 10) : 16u;
			if (d > 15)
				mock_die("kl mmio mock: bad KL_MMIO_MOCK uart= (want two hex digits a byte)\n");
			b = b * 16 + d;
		}
		mock_rx[mock_rx_n++] = (uint8_t)b;
	}
}

static void mock_init(void)
{
	const char *path = getenv("KL_MMIO_LOG");
	mock_fd = path && *path ? open(path, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644) : -1;
	if (mock_fd < 0) {
		mock_fd = 2;
		mock_prefix = "mmio: ";
	}
	const char *init = getenv("KL_MMIO_MOCK");
	while (init && *init) {
		char *end;
		if (strncmp(init, "uart=", 5) == 0) {
			const char *v = init + 5;
			size_t n = strcspn(v, ",");
			mock_uart_in(v, n);
			init = v[n] == ',' ? v + n + 1 : v + n;
			continue;
		}
		if (strncmp(init, "wait=", 5) == 0) {
			const char *v = init + 5;
			size_t n = strcspn(v, ",");
			if (n == 6 && strncmp(v, "enotty", 6) == 0)
				mock_wait_errno = ENOTTY;
			else if (n == 5 && strncmp(v, "eperm", 5) == 0)
				mock_wait_errno = EPERM;
			else
				mock_die("kl mmio mock: bad KL_MMIO_MOCK wait= (want enotty or eperm)\n");
			init = v[n] == ',' ? v + n + 1 : v + n;
			continue;
		}
		uint64_t addr = strtoull(init, &end, 0);
		uint64_t after = 0;
		int scripted = *end == '@';
		if (scripted) {
			if (end[1] < '0' || end[1] > '9')
				mock_die("kl mmio mock: bad KL_MMIO_MOCK (ADDR@N=VALUE needs a number N)\n");
			after = strtoull(end + 1, &end, 0);
		}
		if (*end != '=')
			mock_die("kl mmio mock: bad KL_MMIO_MOCK (want ADDR=VALUE, ADDR@N=VALUE or wait=enotty, comma-separated)\n");
		uint64_t value = strtoull(end + 1, &end, 0);
		if (*end != ',' && *end != 0)
			mock_die("kl mmio mock: bad KL_MMIO_MOCK (want ADDR=VALUE, ADDR@N=VALUE or wait=enotty, comma-separated)\n");
		mock_regs[mock_index(addr)].set = 1;
		if (!scripted) {
			*mock_reg(addr) = value;
		} else {
			if (mock_script_n == MOCK_SCRIPT)
				mock_die("kl mmio mock: more than 64 scripted changes\n");
			mock_script[mock_script_n].addr = addr;
			mock_script[mock_script_n].after = after;
			mock_script[mock_script_n].value = value;
			mock_script_n++;
		}
		init = *end == ',' ? end + 1 : end;
	}
}

/* One log line: PREFIX VERB NAME @ADDR SEP VALUE, in one write. */
static void mock_log(const char *verb, const char *name, int64_t name_len,
		     uint64_t addr, const char *sep, uint64_t v)
{
#ifdef KL_MOCK_TEST
	/* (Only to KL_MMIO_LOG's file.) */
	if (mt_on && mock_fd == 2)
		return;
#endif
	char line[384];
	int n = 0;
	const char *parts[] = { mock_prefix, verb, " " };
	for (int k = 0; k < 3; k++)
		for (const char *c = parts[k]; *c && n < 128; c++)
			line[n++] = *c;
	for (int64_t i = 0; i < name_len && n < 180; i++)
		line[n++] = name[i];
	line[n++] = ' ';
	line[n++] = '@';
	n += fmt_hex(line + n, addr);
	for (const char *c = sep; *c; c++)
		line[n++] = *c;
	n += fmt_hex(line + n, v);
	line[n++] = '\n';
	flush_stdout();
	for (char *p = line; n > 0;) {
		ssize_t w = write(mock_fd, p, (size_t)n);
		if (w < 0 && errno == EINTR)
			continue;
		if (w <= 0)
			break;
		p += w;
		n -= (int)w;
	}
}

uint64_t kl_mmio_read(uint64_t addr, const char *name, int64_t name_len,
		      const struct kl_loc *loc)
{
	(void)loc;
#ifdef KL_MOCK_TEST
	if (mt_on) {
		mt_at(loc);
		if (mt_watching())
			return mt_look(addr);
	}
#endif
	int64_t on = kl_irq_disable();
	int e = errno;
	uint64_t v = mock_sample(addr);
	mock_log("read ", name, name_len, addr, " -> ", v);
	errno = e;
	kl_irq_restore(on);
	return v;
}

void kl_mmio_write(uint64_t addr, uint64_t value, const char *name,
		   int64_t name_len, const struct kl_loc *loc)
{
	(void)loc;
#ifdef KL_MOCK_TEST
	if (mt_on) {
		mt_at(loc);
		mt_wrote(addr, value, name, name_len);
	}
#endif
	int64_t on = kl_irq_disable();
	int e = errno;
	int i = mock_index(addr);
	int modelled = !mock_regs[i].set;
	mock_log("write", name, name_len, addr, " = ", value);
	if (modelled && (addr == MOCK_INT_PENDING || addr == MOCK_TIMER_COUNT)) {
		/* read-only: the write is ignored */
	} else if (modelled && addr == MOCK_TIMER_PERIOD) {
		mock_timer_period = value & 0xffffffffu;
		mock_regs[i].value = mock_timer_period;
		mock_timer_count = 0; /* a new period restarts the count */
	} else if (modelled && addr == MOCK_UART_TX) {
		mock_uart_used = 1;
		mock_regs[i].value = value;
		if (mock_cycles < mock_tx_free) {
			mock_log("drop ", name, name_len, addr, " = ", value);
#ifdef KL_MOCK_TEST
			mt_lost_sent += mt_on;
#endif
		} else {
			char c = (char)value;
#ifdef KL_MOCK_TEST
			if (mt_on)
				mt_send(c);
			else
#endif
			out(1, &c, 1);
			mock_tx_free = mock_cycles + MOCK_UART_BYTE_CYCLES;
		}
	} else {
		mock_regs[i].value = value;
	}
	mock_advance(MOCK_ACCESS);
	errno = e;
	kl_irq_restore(on);
}

static uint64_t now_ns(void);

/* KLMMIO_WAIT as the driver does it: sample at once, then about every
 * 10 ms (each sample a read, for the script) until the register changes
 * (0), the time is up (ETIMEDOUT) or a signal comes (EINTR). */
static int wait_call(uint64_t addr, uint64_t mask, uint64_t old, uint32_t ms,
		     uint64_t *value, const char *name, int64_t name_len,
		     const struct kl_loc *loc)
{
	(void)name;
	(void)name_len;
	(void)loc;
	if (mock_wait_errno)
		return mock_wait_errno;
	uint64_t end = now_ns() + (uint64_t)ms * 1000000u;
	for (;;) {
		int64_t on = kl_irq_disable();
		uint64_t v = mock_sample(addr);
		kl_irq_restore(on);
		*value = v;
		if ((v ^ old) & mask)
			return 0;
		uint64_t now = now_ns();
		if (now >= end)
			return ETIMEDOUT;
		uint64_t ns = end - now < 10000000u ? end - now : 10000000u;
		struct timespec ts = { 0, (long)ns };
		if (nanosleep(&ts, NULL) != 0 && errno == EINTR)
			return EINTR;
	}
}

static uint64_t wait_read(uint64_t addr, const char *name, int64_t name_len,
			  const struct kl_loc *loc)
{
	(void)name;
	(void)name_len;
	(void)loc;
	int64_t on = kl_irq_disable();
	uint64_t v = mock_sample(addr);
	kl_irq_restore(on);
	return v;
}

_Noreturn static void wait_fail(int e, uint64_t addr, const char *name,
				int64_t name_len, const struct kl_loc *loc)
{
	(void)addr;
	(void)name;
	(void)name_len;
	(void)loc;
	(void)e;
	mock_die("kl mmio mock: KLMMIO_WAIT failed\n");
}

/* The log line of a whole `wait change`: what it waited for and how it
 * ended. */
static void wait_log(const char *name, int64_t name_len, uint64_t addr,
		     uint64_t mask, uint64_t old, uint64_t v, int changed)
{
	char sep[96];
	int n = 0;
	const char *p;
	for (p = " mask "; *p; p++)
		sep[n++] = *p;
	n += fmt_hex(sep + n, mask);
	for (p = " old "; *p; p++)
		sep[n++] = *p;
	n += fmt_hex(sep + n, old);
	for (p = changed ? " changed -> " : " timeout -> "; *p; p++)
		sep[n++] = *p;
	sep[n] = 0;
	int64_t on = kl_irq_disable();
	mock_log("wait ", name, name_len, addr, sep, v);
	kl_irq_restore(on);
}
#endif

/*
 * ---- waiting for a register to change (`wait change`) -------------------
 *
 * kl_mmio_wait(addr, mask, old, t, t_signed, scale, &value, name, len, loc)
 * waits until (register & mask) != (old & mask) and returns 1, with the
 * register in *value, or returns 0 when the timeout passes first: t
 * (signed if t_signed; a negative one is 0) times scale milliseconds, or
 * no timeout when scale is 0. A timeout of 0 checks once.
 * - Bare metal: a loop of volatile reads, timed by CLOCK_MS. Interrupts
 *   stay as they are: handlers run while it polls (in a handler or
 *   `critical` they don't, but the register and the clock change anyway).
 * - The board's Linux: KLMMIO_WAIT, in pieces of at most an hour. A signal
 *   (an `every` timer's) ends a piece with EINTR, and the wait goes on for
 *   the time that is left, by HOST_CLOCK. A kernel without the call
 *   (ENOTTY), or a register the driver can't wait for (EPERM), is polled
 *   instead: a KLMMIO_READ every 10 ms with nanosleep in between.
 * - The mock: the same code, with a model of the driver's call.
 * All of it is async-signal-safe (ioctl, clock_gettime, nanosleep), so an
 * `every` body may wait; errno is kept.
 */

/* The timeout in ms; UINT64_MAX means none (and stands for any timeout
 * too long to matter: more than 500 million years). */
static uint64_t wait_ms(int64_t t, int64_t t_signed, int64_t scale)
{
	if (scale == 0)
		return UINT64_MAX;
	if (t_signed && t < 0)
		return 0;
	if ((uint64_t)t > UINT64_MAX / 2 / (uint64_t)scale)
		return UINT64_MAX;
	return (uint64_t)t * (uint64_t)scale;
}

#ifdef KL_TASKS
static uint64_t task_reg(uint64_t addr, const char *name, int64_t name_len, const struct kl_loc *loc)
{
#ifdef KL_BAREMETAL
	(void)name;
	(void)name_len;
	(void)loc;
	return *(volatile uint64_t *)(uintptr_t)addr;
#else
	return wait_read(addr, name, name_len, loc);
#endif
}
#endif

#ifdef KL_BAREMETAL
#define CLOCK_MS_NOW (*(volatile uint64_t *)0xF00F0040u)

int64_t kl_mmio_wait(uint64_t addr, uint64_t mask, uint64_t old, int64_t t,
		     int64_t t_signed, int64_t scale, uint64_t *value,
		     const char *name, int64_t name_len, const struct kl_loc *loc)
{
	(void)name;
	(void)name_len;
	(void)loc;
#ifdef KL_TASKS
	int64_t r = task_reg_wait(addr, mask, old, t, t_signed, scale, value, name, name_len, loc);
	if (r >= 0)
		return r;
#endif
	uint64_t ms = wait_ms(t, t_signed, scale);
	volatile uint64_t *reg = (volatile uint64_t *)(uintptr_t)addr;
	uint64_t start = CLOCK_MS_NOW;
	for (;;) {
		uint64_t v = *reg;
		*value = v;
		if ((v ^ old) & mask)
			return 1;
		if (ms != UINT64_MAX && CLOCK_MS_NOW - start >= ms)
			return 0;
	}
}
#elif defined(KL_MMIO_LINUX) || defined(KL_MMIO_MOCK)
#define WAIT_MAX_MS 3600000u /* KLMMIO_WAIT's longest timeout */
#define WAIT_POLL_NS 10000000u /* the polling fallback's period: 10 ms */

static uint64_t now_ns(void)
{
	struct timespec ts;
	clock_gettime(HOST_CLOCK, &ts);
	return (uint64_t)ts.tv_sec * 1000000000u + (uint64_t)ts.tv_nsec;
}

/* Without KLMMIO_WAIT: read every 10 ms until the change or the deadline
 * (forever: none). */
static int64_t wait_poll(uint64_t addr, uint64_t mask, uint64_t old, int forever,
			 uint64_t deadline, uint64_t *value, const char *name,
			 int64_t name_len, const struct kl_loc *loc)
{
	for (;;) {
		uint64_t v = wait_read(addr, name, name_len, loc);
		*value = v;
		if ((v ^ old) & mask)
			return 1;
		uint64_t now = now_ns();
		if (!forever && now >= deadline)
			return 0;
		uint64_t ns = WAIT_POLL_NS;
		if (!forever && deadline - now < ns)
			ns = deadline - now;
		struct timespec ts = { 0, (long)ns };
		nanosleep(&ts, NULL); /* a signal just ends the sleep early */
	}
}

static int64_t wait_change(uint64_t addr, uint64_t mask, uint64_t old,
			   uint64_t ms, uint64_t *value, const char *name,
			   int64_t name_len, const struct kl_loc *loc)
{
	uint64_t start = now_ns();
	int forever = ms == UINT64_MAX || ms > (UINT64_MAX - start) / 1000000u;
	uint64_t deadline = forever ? 0 : start + ms * 1000000u;
	for (;;) {
		uint64_t left = WAIT_MAX_MS;
		if (!forever) {
			uint64_t now = now_ns();
			/* Rounded up, so that the kernel's timeout ends at or
			 * after the deadline. */
			uint64_t l = now >= deadline ? 0 : (deadline - now + 999999u) / 1000000u;
			if (l < left)
				left = l;
		}
		int r = wait_call(addr, mask, old, (uint32_t)left, value, name, name_len, loc);
		if (r == 0)
			return 1;
		if (r == ETIMEDOUT) {
			if (!forever && now_ns() >= deadline)
				return 0;
			continue; /* a piece of a longer wait, or it ended early */
		}
		if (r == EINTR)
			continue; /* a signal: go on for the time left */
		if (r == ENOTTY || r == EPERM)
			return wait_poll(addr, mask, old, forever, deadline, value, name, name_len, loc);
		wait_fail(r, addr, name, name_len, loc);
	}
}

int64_t kl_mmio_wait(uint64_t addr, uint64_t mask, uint64_t old, int64_t t,
		     int64_t t_signed, int64_t scale, uint64_t *value,
		     const char *name, int64_t name_len, const struct kl_loc *loc)
{
#ifdef KL_MOCK_TEST
	if (mt_on)
		return mt_reg_wait(addr, mask, old, wait_ms(t, t_signed, scale), value, name, name_len, loc);
#endif
	int e = errno;
#ifdef KL_TASKS
	int64_t changed = task_reg_wait(addr, mask, old, t, t_signed, scale, value, name, name_len, loc);
	if (changed < 0)
		changed = wait_change(addr, mask, old, wait_ms(t, t_signed, scale), value, name, name_len, loc);
#else
	int64_t changed = wait_change(addr, mask, old, wait_ms(t, t_signed, scale), value, name, name_len, loc);
#endif
#ifdef KL_MMIO_MOCK
	wait_log(name, name_len, addr, mask, old, *value, (int)changed);
#endif
	errno = e;
	return changed;
}
#endif

/*
 * ---- the CPU's intrinsics (milestone H, lib/cpu.kl) ---------------------
 *
 * On KlaussCPU most are instructions in the IR (MFSR, MTSR, WAIT, DELAYR,
 * DCBZ). The cache operations are the cache controller's registers, here
 * for bare metal and the mock alike: kl_cpu_cache(op, addr, len), op 0
 * dcache_flush, 1 dcache_invalidate, 2 icache_invalidate, 3
 * dcache_clean_range, 4 dcache_invalidate_range, 5 icache_invalidate_range.
 * As the kernel does (klausscpu-runtime linux/arch/klausscpu/mm/
 * cacheflush.c): wait for MNT_BUSY to drop, write the registers with
 * interrupts off (a handler's own operation can't come between them), wait
 * for the walk; a range covers its partial first line (LEN from ADDR & ~31)
 * and goes as operations of at most 2048 lines (a larger one would become
 * a whole-cache walk); without the range operations (CPU_FEATURES[27]),
 * or above 2048 lines for a clean, 8192 for an invalidate and 2048 for the
 * I-cache, the whole cache. Addresses are physical, which bare metal's are.
 * The mock logs the same register accesses (with its CPU_FEATURES, 0
 * unless KL_MMIO_MOCK sets it: an older bitstream, the whole cache).
 */
#if defined(KL_BAREMETAL) || defined(KL_MMIO_MOCK)
#define CPU_CACHE 0xf0050000u
#ifdef KL_BAREMETAL
#define CACHE_RD(off, name) (*(volatile uint64_t *)(uintptr_t)(CPU_CACHE + (off)))
#define CACHE_WR(off, v, name) (*(volatile uint64_t *)(uintptr_t)(CPU_CACHE + (off)) = (v))
#define FEATURES_RD() (*(volatile uint64_t *)0xF00F0048u)
#else
#define CACHE_RD(off, name) kl_mmio_read(CPU_CACHE + (off), name, (int64_t)sizeof name - 1, NULL)
#define CACHE_WR(off, v, name) kl_mmio_write(CPU_CACHE + (off), (v), name, (int64_t)sizeof name - 1, NULL)
#define FEATURES_RD() kl_mmio_read(0xf00f0048u, "Timer.cpu_features", 18, NULL)
#endif
#define CACHE_FLUSH 0x2u
#define CACHE_INVALIDATE 0x4u
#define CACHE_ICACHE_INV 0x8u
#define CACHE_RANGE_CLEAN 0x10u
#define CACHE_RANGE_INV 0x20u
#define CACHE_RANGE_IINV 0x40u
#define CACHE_RANGE_LINES 2048u

static void cache_wait(void)
{
	while (CACHE_RD(0x10, "Cache.status") & 1u)
		;
}

static void cache_op(uint64_t ctrl, uint64_t addr, uint64_t len)
{
	int64_t on;
	for (;;) {
		cache_wait();
		on = kl_irq_disable();
		if (!(CACHE_RD(0x10, "Cache.status") & 1u))
			break;
		kl_irq_restore(on); /* a handler's walk started meanwhile */
	}
	if (ctrl & (CACHE_RANGE_CLEAN | CACHE_RANGE_INV | CACHE_RANGE_IINV)) {
		uint64_t start = addr & ~(uint64_t)31;
		CACHE_WR(0x30, start, "Cache.op_addr");
		CACHE_WR(0x38, len + (addr - start), "Cache.op_len");
	}
	CACHE_WR(0x00, ctrl, "Cache.ctrl");
	kl_irq_restore(on);
	cache_wait();
}

void kl_cpu_cache(int64_t op, uint64_t addr, uint64_t len)
{
	switch (op) {
	case 0:
		cache_op(CACHE_FLUSH, 0, 0);
		return;
	case 1:
		cache_op(CACHE_INVALIDATE, 0, 0);
		return;
	case 2:
		cache_op(CACHE_ICACHE_INV, 0, 0);
		return;
	}
	if (len == 0)
		return;
	/* A range that wraps (a "negative" length), or on bare metal goes past
	 * the 32-bit address space, is the whole cache: safe (FLUSH and
	 * INVALIDATE write dirty lines back), where the walk would do nothing
	 * (the milestone H review). The kernel's cacheflush refuses it. */
	uint64_t last = addr + len - 1;
#ifdef KL_BAREMETAL
	int wraps = last < addr || (last >> 32) != 0;
#else
	int wraps = last < addr;
#endif
	if (wraps) {
		cache_op(op == 5 ? CACHE_ICACHE_INV : op == 3 ? CACHE_FLUSH : CACHE_INVALIDATE, 0, 0);
		return;
	}
	uint64_t lines = (last >> 5) - (addr >> 5) + 1;
	int ranges = (FEATURES_RD() >> 27) & 1u;
	if (op == 5) {
		if (ranges && lines < CACHE_RANGE_LINES)
			cache_op(CACHE_RANGE_IINV, addr, len);
		else
			cache_op(CACHE_ICACHE_INV, 0, 0);
		return;
	}
	uint64_t max = op == 3 ? CACHE_RANGE_LINES : 4 * CACHE_RANGE_LINES;
	if (!ranges || lines > max) {
		cache_op(op == 3 ? CACHE_FLUSH : CACHE_INVALIDATE, 0, 0);
		return;
	}
	uint64_t ctrl = op == 3 ? CACHE_RANGE_CLEAN : CACHE_RANGE_INV;
	uint64_t end = addr + len;
	while (addr < end) {
		uint64_t next = (addr & ~(uint64_t)31) + CACHE_RANGE_LINES * 32u;
		uint64_t n = (end < next ? end : next) - addr;
		cache_op(ctrl, addr, n);
		addr += n;
	}
}
#endif

#ifdef KL_MMIO_MOCK
/* The mock's system registers (CPU_ARCHITECTURE.md §13.2-13.5's numbers):
 * STATUS reads 0 (supervisor mode, interrupts on), CYCLE the mock time. */
static uint64_t mock_sr[0x44];

uint64_t kl_cpu_mfsr(int64_t sr, const char *name, int64_t name_len)
{
	int64_t on = kl_irq_disable();
	int e = errno;
	uint64_t v = sr == 8 ? mock_cycles : (sr >= 0 && sr < 0x44 ? mock_sr[sr] : 0);
	mock_log("mfsr ", name, name_len, (uint64_t)sr, " -> ", v);
	mock_advance(MOCK_ACCESS);
	errno = e;
	kl_irq_restore(on);
	return v;
}

/* The bits of a TLB register an MTSR keeps (klausscc's system.rs and
   mmu.rs, as the CPU's): TLB_HI VPN, G and ASID; TLB_LO PFN and X W R V;
   TLB_INDEX P and the index of one of 32 entries; ASID 8 bits; TLBVEC
   4-aligned. Other registers keep what is written. */
#define MOCK_TLB_HI_BITS 0xffff01ffu
#define MOCK_TLB_LO_BITS 0x07ff000fu
static uint64_t mock_sr_bits(int64_t sr, uint64_t v)
{
	switch (sr) {
	case 0x30: return v & MOCK_TLB_HI_BITS;
	case 0x31: return v & MOCK_TLB_LO_BITS;
	case 0x32: return v & 0x8000001fu;
	case 0x33: return v & 0xffu;
	case 0x34: return v & 0xfffffffcu;
	default: return v;
	}
}

void kl_cpu_mtsr(int64_t sr, uint64_t v, const char *name, int64_t name_len)
{
#ifdef KL_MOCK_TEST
	if (mt_on)
		mt_live("write a system register");
#endif
	int64_t on = kl_irq_disable();
	int e = errno;
	if (sr >= 0 && sr < 0x44 && sr != 8)
		mock_sr[sr] = mock_sr_bits(sr, v);
	mock_log("mtsr ", name, name_len, (uint64_t)sr, " = ", v);
	mock_advance(MOCK_ACCESS);
	errno = e;
	kl_irq_restore(on);
}

/* The value of a register of the file, without making one. */
static uint64_t mock_peek(uint64_t addr)
{
	for (int i = 0; i < mock_n; i++)
		if (mock_regs[i].addr == addr)
			return mock_regs[i].value;
	return 0;
}

#define MOCK_INT_MASK 0xf00f0000u
#define MOCK_INT_VEC0 0xf00f0010u

/* WAIT: mock time runs to the timer's next expiry (klausscc's
 * skip_to_timer_expiry), which sets INT_PENDING's timer bit. When nothing
 * can wake the CPU (the timer's INT_MASK bit or INT_VEC0 is 0, and no
 * `every` timer runs), the board and klausscc (WaitForever) stop for good:
 * the mock stops the program. */
void kl_cpu_wait(void)
{
#ifdef KL_MOCK_TEST
	if (mt_on && mt_cpu_wait())
		return;
#endif
	int64_t on = kl_irq_disable();
	int e = errno;
	if (!kl_signals && (!(mock_peek(MOCK_INT_MASK) & 1u) || mock_peek(MOCK_INT_VEC0) == 0))
		mock_die("kl mmio mock: cpu.wait() with no interrupt to wake the CPU (INT_MASK's timer bit or INT_VEC0 is 0): it would wait forever on the board\n");
	uint64_t left = mock_timer_period >= mock_timer_count ? mock_timer_period - mock_timer_count + 1 : 1;
	mock_log("wait ", "cpu", 3, 0, " cycles ", left);
	mock_advance(left);
	errno = e;
	kl_irq_restore(on);
}

void kl_cpu_delay(uint64_t units)
{
#ifdef KL_MOCK_TEST
	if (mt_on) {
		mt_live("wait");
		mock_log("delay", "cpu", 3, 0, " units ", units);
		mt_advance((uint64_t)(uint32_t)units * 8192u);
		return;
	}
#endif
	int64_t on = kl_irq_disable();
	int e = errno;
	mock_log("delay", "cpu", 3, 0, " units ", units);
	mock_advance((uint64_t)(uint32_t)units * 8192u); /* DELAYR reads rs1[31:0] */
	errno = e;
	kl_irq_restore(on);
}

void kl_cpu_dcbz(uint64_t addr)
{
	int64_t on = kl_irq_disable();
	int e = errno;
	mock_log("dcbz ", "cpu", 3, addr & ~(uint64_t)31, " bytes ", 32);
	memset((void *)(uintptr_t)(addr & ~(uint64_t)31), 0, 32);
	mock_advance(MOCK_ACCESS);
	errno = e;
	kl_irq_restore(on);
}

/* The TLB (milestone Q2): 32 entries, as the board's, of {TLB_HI, TLB_LO}
 * with the bits the registers have (klausscc's TLB_HI_BITS, TLB_LO_BITS);
 * the index is TLB_INDEX's [4:0]. kl_cpu_tlb(op): 0 TLBWI, 1 TLBR, 2 TLBP,
 * 3 TLBINV, as CPU_ARCHITECTURE.md §13.4 (and klausscc's mmu.rs) say. */
#define MOCK_TLB 32
static struct {
	uint32_t hi, lo;
} mock_tlb[MOCK_TLB];

void kl_cpu_tlb(int64_t op)
{
	int64_t on = kl_irq_disable();
	int e = errno;
	unsigned i = (unsigned)(mock_sr[0x32] & (MOCK_TLB - 1));
	switch (op) {
	case 0:
		mock_tlb[i].hi = (uint32_t)mock_sr[0x30] & MOCK_TLB_HI_BITS;
		mock_tlb[i].lo = (uint32_t)mock_sr[0x31] & MOCK_TLB_LO_BITS;
		mock_log("tlbwi", "cpu", 3, i, " = ", (uint64_t)mock_tlb[i].hi << 32 | mock_tlb[i].lo);
		break;
	case 1:
		mock_sr[0x30] = mock_tlb[i].hi;
		mock_sr[0x31] = mock_tlb[i].lo;
		mock_log("tlbr ", "cpu", 3, i, " -> ", (uint64_t)mock_tlb[i].hi << 32 | mock_tlb[i].lo);
		break;
	case 2: {
		/* A valid entry of TLB_HI's VPN, global or of TLB_HI's ASID. */
		uint32_t hi = (uint32_t)mock_sr[0x30];
		int hit = -1;
		for (int k = 0; k < MOCK_TLB && hit < 0; k++)
			if ((mock_tlb[k].lo & 1u) && (mock_tlb[k].hi >> 16) == (hi >> 16) &&
			    ((mock_tlb[k].hi & 0x100u) || (mock_tlb[k].hi & 0xffu) == (hi & 0xffu)))
				hit = k;
		if (hit >= 0)
			mock_sr[0x32] = (uint64_t)hit;
		else
			mock_sr[0x32] |= 1u << 31;
		mock_log("tlbp ", "cpu", 3, hi, " -> ", mock_sr[0x32]);
		break;
	}
	default:
		for (int k = 0; k < MOCK_TLB; k++)
			mock_tlb[k].lo &= ~1u;
		mock_log("tlbinv", "cpu", 3, 0, " entries ", MOCK_TLB);
	}
	mock_advance(MOCK_ACCESS);
	errno = e;
	kl_irq_restore(on);
}

/* SYSCALL (milestone Q2): the board's Linux numbers (the generic ones)
 * that mean the same on the PC run as the PC's own system calls; every
 * other number is ENOSYS, as an unknown one is under Linux. Each is
 * logged. Kl's buffered standard output goes out first, as on the board. */
#ifdef __APPLE__
/* (macOS's syscall() is deprecated, and its gettid another call.) */
enum { SYS_read, SYS_write, SYS_getpid, SYS_gettid };

static long mac_syscall(int n, ...)
{
	if (n == SYS_read || n == SYS_write) {
		va_list ap;
		va_start(ap, n);
		int fd = (int)va_arg(ap, long);
		void *p = (void *)va_arg(ap, long);
		size_t len = (size_t)va_arg(ap, long);
		va_end(ap);
		return n == SYS_read ? read(fd, p, len) : write(fd, p, len);
	}
	/* The main thread's number is the process's, as on Linux. */
	if (n == SYS_getpid || pthread_main_np())
		return getpid();
	uint64_t id = 0;
	pthread_threadid_np(NULL, &id);
	return (long)id;
}
#define syscall mac_syscall
#else
#include <sys/syscall.h>
#endif
int64_t kl_cpu_syscall(int64_t n, int64_t a0, int64_t a1, int64_t a2, int64_t a3, int64_t a4, int64_t a5)
{
	(void)a3;
	(void)a4;
	(void)a5;
	flush_stdout();
	int e = errno;
	const char *what = "nosys";
	long r = -1;
	errno = ENOSYS;
	switch (n) {
	case 63:
		what = "read";
		r = syscall(SYS_read, (long)a0, (long)a1, (long)a2);
		break;
	case 64:
		what = "write";
		r = syscall(SYS_write, (long)a0, (long)a1, (long)a2);
		break;
	case 172:
		what = "getpid";
		r = syscall(SYS_getpid);
		break;
	case 178:
		what = "gettid";
		r = syscall(SYS_gettid);
		break;
	}
	int64_t v = r == -1 ? -(int64_t)errno_linux(errno) : (int64_t)r;
	mock_log("syscall", what, (int64_t)strlen(what), (uint64_t)n, " -> ", (uint64_t)v);
	errno = e;
	return v;
}
#elif !defined(KL_BAREMETAL) && !defined(__klausscpu__)
/* x86_64 with --mmio linux (the Linux backend on the PC, for tests): the
 * CPU's intrinsics have no mock here. */
static _Noreturn void no_cpu(void)
{
	out_str(2, "the CPU's intrinsics (use cpu;) run on the board or the PC's mock, not with --mmio linux on the PC\n");
	kl_exit(102);
}
uint64_t kl_cpu_mfsr(int64_t sr, const char *name, int64_t name_len) { (void)sr; (void)name; (void)name_len; no_cpu(); }
void kl_cpu_mtsr(int64_t sr, uint64_t v, const char *name, int64_t name_len) { (void)sr; (void)v; (void)name; (void)name_len; no_cpu(); }
void kl_cpu_wait(void) { no_cpu(); }
void kl_cpu_delay(uint64_t units) { (void)units; no_cpu(); }
void kl_cpu_dcbz(uint64_t addr) { (void)addr; no_cpu(); }
void kl_cpu_cache(int64_t op, uint64_t addr, uint64_t len) { (void)op; (void)addr; (void)len; no_cpu(); }
void kl_cpu_tlb(int64_t op) { (void)op; no_cpu(); }
int64_t kl_cpu_syscall(int64_t n, int64_t a0, int64_t a1, int64_t a2, int64_t a3, int64_t a4, int64_t a5)
{
	(void)n; (void)a0; (void)a1; (void)a2; (void)a3; (void)a4; (void)a5;
	no_cpu();
}
#elif defined(__klausscpu__) && !defined(KL_BAREMETAL)
/* SYSCALL under the board's Linux (milestone Q2): klausscpu's ABI, as
 * musl's arch/klausscpu/syscall_arch.h: the number in r12, the arguments
 * in r0-r5, the result in r12 (a negative errno on failure). Kl's buffered
 * standard output goes out first, so the output stays in order. */
int64_t kl_cpu_syscall(int64_t n, int64_t a0, int64_t a1, int64_t a2, int64_t a3, int64_t a4, int64_t a5)
{
	flush_stdout();
	register long r12 __asm__("r12") = (long)n;
	register long r0 __asm__("r0") = (long)a0;
	register long r1 __asm__("r1") = (long)a1;
	register long r2 __asm__("r2") = (long)a2;
	register long r3 __asm__("r3") = (long)a3;
	register long r4 __asm__("r4") = (long)a4;
	register long r5 __asm__("r5") = (long)a5;
	__asm__ __volatile__("syscall" : "+r"(r12) : "r"(r0), "r"(r1), "r"(r2), "r"(r3), "r"(r4), "r"(r5) : "memory");
	return r12;
}
#endif

#ifdef KL_MOCK_TEST
/*
 * ---- a test's clock (lib/mock.kl) ----------------------------------------
 *
 * A test that uses the `mock` library runs on the mock's clock alone, and
 * what happens in it depends on nothing else (SELF_HOSTING_PLAN §166). klc
 * defines KL_MOCK_TEST for a test program with such a test, whose branch of
 * the entry calls kl_mock_begin (mt_on) before the handlers are started;
 * the program's other tests run as ever.
 *
 * The clock (mock_cycles) moves by a register access (100 cycles, 1 us),
 * by a byte sent, and by a wait. mt_to moves it and does on the way what
 * falls due, in the order of time; at one moment, first the `mock.after`
 * closures (in the order given), then the `every` handlers (in declaration
 * order), then the hand-over to the test.
 *
 * - An `after` closure is the world outside (`mt_outside`): it runs at its
 *   time whatever the program does, also in `critical` and in a handler,
 *   and the clock stands still for it.
 * - Handlers and the hand-over wait for the end of `critical` (mt_irq) and
 *   of a handler (kl_in_handler).
 *
 * Who runs (`mt_side`): the test, until it calls mock.start; then the
 * program or the test, one at a time, each on a thread of its own, handing
 * over (mt_hand_over) in mock.run_for and when its time is up. While the
 * program is paused the test only watches: its reads change nothing and
 * take no time, and it can't write a register or wait.
 */

enum { MT_TEST, MT_PROGRAM, MT_WATCHER };
static int mt_side = MT_TEST;
static int mt_done; /* the program mock.start started has returned */
static int mt_outside;
static int mt_irq = 1;
/* run_for's end, and how long after it the program may be in `critical` or
 * in a handler: a second. */
static uint64_t mt_limit = UINT64_MAX;
#define MT_OVERRUN (1000 * (uint64_t)MOCK_MS)

/* Where: the test's declaration, the last mock.* call or register access. */
static const struct kl_loc *mt_loc;

static void mt_at(const struct kl_loc *loc)
{
	if (loc)
		mt_loc = loc;
}

static void mt_advance(uint64_t cycles);
static void mt_live(const char *what);
static int mt_watching(void);
static int64_t mt_looks, mt_polls; /* the test's, while the program is paused */

/* klc's code in each round of a loop that only waits (`wait until`): the
 * clock goes on, by 1 us if the condition's own accesses didn't move it. */
void kl_mock_poll(void)
{
	static uint64_t last = UINT64_MAX;
	if (!mt_on)
		return;
	if (mt_watching()) {
		if (++mt_polls > 10000000)
			mt_live("wait");
		return;
	}
	if (mock_cycles == last)
		mt_advance(MOCK_ACCESS);
	last = mock_cycles;
}

/* klc's code before each call of a `mock` function. */
void kl_mock_at(const struct kl_loc *loc)
{
	mt_at(loc);
}

_Noreturn static void mt_panic(const char *a, const char *b, int64_t n, const char *c)
{
	panic_head(mt_loc);
	out_str(2, a);
	out(2, b, n);
	out_str(2, c);
	out_str(2, "\n");
	panic_exit();
}

_Noreturn static void mt_fail(const char *msg)
{
	mt_panic(msg, "", 0, "");
}

static int mt_watching(void)
{
	return mt_side == MT_WATCHER || mt_outside;
}

/* The clock must be free to move for the caller to `what`. */
static void mt_live(const char *what)
{
	if (mt_outside)
		mt_panic("a closure given to `mock.after` can't ", what, (int64_t)strlen(what),
			 ": it plays the world outside the program, and the clock stands still for it");
	if (mt_side == MT_WATCHER)
		mt_panic("the test can't ", what, (int64_t)strlen(what),
			 " after `mock.start`: the program is paused; let time pass with `mock.run_for` or `mock.run_until`");
}

static void *mt_grow(void *p, int64_t n, int64_t *cap, size_t size)
{
	if (n < *cap)
		return p;
	*cap = *cap ? 2 * *cap : 64;
	p = realloc(p, (size_t)*cap * size);
	if (!p)
		mt_fail("out of memory");
	return p;
}

/* The `after` closures to come, sorted by time, those of one time in the
 * order they were given. */
struct kl_event { /* lib/mock.kl's `Event` */
	void (*run)(void *closure);
	void *closure;
};
struct mt_event {
	uint64_t at;
	struct kl_event e;
};
static struct mt_event *mt_events;
static int64_t mt_event_n, mt_event_cap;

/* The `every` handlers, in declaration order. */
struct mt_handler {
	uint64_t next, period;
	void (*body)(void);
};
static struct mt_handler *mt_handlers;
static int64_t mt_handler_n;

static void mt_every(int64_t n, const int64_t *ms, void (*const *bodies)(void))
{
	mt_handlers = calloc((size_t)n, sizeof *mt_handlers);
	if (!mt_handlers)
		mt_fail("out of memory");
	mt_handler_n = n;
	for (int64_t k = 0; k < n; k++) {
		mt_handlers[k].period = (uint64_t)ms[k] * MOCK_MS;
		mt_handlers[k].next = mock_cycles + mt_handlers[k].period;
		mt_handlers[k].body = bodies[k];
	}
}

/* The handler due first (NULL: none, or the program is over). */
static struct mt_handler *mt_next_handler(void)
{
	struct mt_handler *h = NULL;
	for (int64_t k = 0; k < mt_handler_n && !mt_done; k++)
		if (!h || mt_handlers[k].next < h->next)
			h = &mt_handlers[k];
	return h;
}

static void mt_run_handler(struct mt_handler *h)
{
	/* The next run is the next multiple of the period: runs missed by a
	 * whole period are lost, as with every_dispatch. */
	uint64_t next = h->next + h->period;
	if (next <= mock_cycles)
		next += ((mock_cycles - next) / h->period + 1) * h->period;
	h->next = next;
	int e = errno;
	mt_irq = 0;
	kl_in_handler = 1;
	h->body();
	kl_in_handler = 0;
	mt_irq = 1;
#ifdef KL_TASKS
	task_event();
#endif
	errno = e;
}

static void mt_run_event(void)
{
	struct kl_event ev = mt_events[0].e;
	memmove(mt_events, mt_events + 1, (size_t)--mt_event_n * sizeof *mt_events);
	int e = errno;
	const struct kl_loc *loc = mt_loc;
	mt_outside = 1;
	mt_looks = mt_polls = 0;
	ev.run(ev.closure);
	mt_outside = 0;
#ifdef KL_TASKS
	task_event();
#endif
	mt_loc = loc;
	errno = e;
}

/* The clock's hands, and what counts with them: the timer. */
static void mt_set_clock(uint64_t t)
{
	if (t <= mock_cycles)
		return;
	uint64_t count = mock_timer_count + (t - mock_cycles), turn = mock_timer_period + 1;
	if (count >= turn) {
		mock_timer_pending = 1;
		count %= turn;
	}
	mock_timer_count = count;
	mock_cycles = t;
}

static void mt_hand_over(void);

/* The clock goes to `t` (or stays, if it is past it already), and what is
 * due by then is done. */
static void mt_to(uint64_t t)
{
	for (;;) {
		int open = mt_irq && !kl_in_handler;
		uint64_t at = UINT64_MAX;
		struct mt_handler *h = NULL;
		if (open && (h = mt_next_handler()))
			at = h->next;
		if (mt_event_n && mt_events[0].at <= at) {
			at = mt_events[0].at;
			h = NULL;
		}
		int pause = open && mt_side == MT_PROGRAM && mt_limit < at;
		if (pause)
			at = mt_limit;
		if (at == UINT64_MAX || (at > t && at > mock_cycles))
			break;
		mt_set_clock(at);
		if (pause)
			mt_hand_over();
		else if (h)
			mt_run_handler(h);
		else
			mt_run_event();
	}
	mt_set_clock(t);
	if (mt_limit < UINT64_MAX - MT_OVERRUN && mock_cycles > mt_limit + MT_OVERRUN) {
		if (kl_in_handler)
			mt_fail("an `every` handler is still running 1 s after the time given to `mock.run_for` was up");
		mt_fail("the program is still in `critical` 1 s after the time given to `mock.run_for` was up");
	}
}

static uint64_t mt_plus(uint64_t cycles)
{
	return cycles > UINT64_MAX - 1 - mock_cycles ? UINT64_MAX - 1 : mock_cycles + cycles;
}

static int mt_used; /* the code tested has used a register or waited */

static void mt_advance(uint64_t cycles)
{
	if (mt_watching())
		return;
	mt_used = 1;
	mt_to(mt_plus(cycles));
}

static int64_t mt_irq_disable(void)
{
	int64_t on = mt_irq;
	mt_irq = 0;
	return on;
}

static void mt_irq_restore(int64_t on)
{
	if (!on)
		return;
	mt_irq = 1;
	if (!mt_watching())
		mt_to(mock_cycles);
}

/* A sleep with interrupts off, which the caller turns on next: until a
 * handler or the hand-over is due, or until `until`. */
static void mt_irq_wait(uint64_t until)
{
	mt_live("wait");
	uint64_t t = until;
	if (!kl_in_handler) {
		struct mt_handler *h = mt_next_handler();
		if (h && h->next < t)
			t = h->next;
		if (mt_side == MT_PROGRAM && mt_limit < t)
			t = mt_limit;
	}
	if (t == UINT64_MAX)
		mt_fail("this wait would never end: no handler is left to end it");
	mt_to(t);
}

static int64_t mt_deadline(int64_t t, int64_t scale)
{
	uint64_t unit = (uint64_t)scale * MOCK_MS;
	if ((uint64_t)t > (INT64_MAX - mock_cycles) / unit)
		return INT64_MAX;
	return (int64_t)(mock_cycles + (uint64_t)t * unit);
}

static int64_t mt_irq_wait_until(int64_t until)
{
	if (mock_cycles >= (uint64_t)until)
		return 0;
	mt_irq_wait(until == INT64_MAX ? UINT64_MAX : (uint64_t)until);
	return 1;
}

/* Is a `within`'s end (mt_deadline) over? */
static int mt_past(int64_t until)
{
	return mock_cycles >= (uint64_t)until;
}

/* The same clock in ns, for `wait N ms`: kl_clock_now and kl_clock_sleep. (It
 * stops after 146 years.) */
#define MT_CYCLE_NS 10
static int64_t mt_clock_now(void)
{
	uint64_t most = INT64_MAX / (2 * MT_CYCLE_NS);
	return (int64_t)((mock_cycles < most ? mock_cycles : most) * MT_CYCLE_NS);
}

static void mt_clock_sleep(int64_t until)
{
	uint64_t t = until == INT64_MAX ? UINT64_MAX : ((uint64_t)until + MT_CYCLE_NS - 1) / MT_CYCLE_NS;
	mt_used = 1;
	if (mock_cycles < t)
		mt_irq_wait(t);
}

static uint64_t mt_now_ms(void)
{
	return mock_cycles / MOCK_MS;
}

static void mt_sleep_ms(uint64_t ms)
{
	mt_live("sleep");
	mt_advance(ms > UINT64_MAX / MOCK_MS ? UINT64_MAX : ms * MOCK_MS);
}

/* cpu.wait(): until the next `every` handler. (0: the program has none, and
 * the timer's own registers say, as outside tests.) */
static int mt_cpu_wait(void)
{
	mt_live("wait");
	if (!mt_handler_n || mt_done)
		return 0;
	mock_log("wait ", "cpu", 3, 0, " cycles ", mt_next_handler()->next - mock_cycles);
	mt_irq_wait(UINT64_MAX);
	if (mt_irq)
		mt_to(mock_cycles);
	return 1;
}

/* `wait change`: a look at every microsecond of the clock, as on bare
 * metal (the driver looks about every 10 ms). */
static int64_t mt_reg_wait(uint64_t addr, uint64_t mask, uint64_t old, uint64_t ms,
			   uint64_t *value, const char *name, int64_t name_len,
			   const struct kl_loc *loc)
{
	mt_at(loc);
	mt_live("wait");
	uint64_t end = ms > UINT64_MAX / MOCK_MS ? UINT64_MAX : mt_plus(ms * MOCK_MS);
	int changed;
	for (;;) {
		uint64_t v = mock_sample(addr);
		*value = v;
		changed = ((v ^ old) & mask) != 0;
		if (changed || (ms != UINT64_MAX && mock_cycles >= end))
			break;
	}
	wait_log(name, name_len, addr, mask, old, *value, changed);
	return changed;
}

/* ---- what the program did ---- */

/* The writes so far; past the limit only their number is known. */
#define MT_WRITES (1 << 21)
struct mt_write {
	uint64_t value, at;
	uint32_t reg;
};
static struct mt_write *mt_write_log;
static int64_t mt_write_n, mt_write_cap;
static struct {
	uint64_t value;
	uint64_t n;
} mt_last[MOCK_REGS];

static void mt_wrote(uint64_t addr, uint64_t v, const char *name, int64_t name_len)
{
	if (mt_outside)
		mt_panic("a closure given to `mock.after` can't write `", name, name_len,
			 "`: it plays the world outside the program; `mock.set` changes what the program reads");
	if (mt_side == MT_WATCHER)
		mt_panic("the test can't write `", name, name_len,
			 "` after `mock.start`: the registers are the program's; `mock.set` changes what it reads");
	int i = mock_index(addr);
	mt_last[i].value = v;
	mt_last[i].n++;
	if (mt_write_n == MT_WRITES)
		return;
	mt_write_log = mt_grow(mt_write_log, mt_write_n, &mt_write_cap, sizeof *mt_write_log);
	mt_write_log[mt_write_n++] = (struct mt_write){ v, mock_cycles, (uint32_t)i };
}

/* The last value written to `addr` in *value; 0 if none was. */
int64_t kl_mock_last(uint64_t addr, uint64_t *value)
{
	int i = mock_index(addr);
	*value = mt_last[i].value;
	return mt_last[i].n != 0;
}

/* The first write to `addr` from number `k` on: its value and time (us),
 * and the number after it; -1 if there is none. */
int64_t kl_mock_write(uint64_t addr, int64_t k, uint64_t *value, int64_t *at_us)
{
	int i = mock_index(addr);
	for (; k < mt_write_n; k++)
		if (mt_write_log[k].reg == (uint32_t)i) {
			*value = mt_write_log[k].value;
			*at_us = (int64_t)(mt_write_log[k].at / MOCK_ACCESS);
			return k + 1;
		}
	if (mt_write_n == MT_WRITES)
		mt_fail("the program wrote registers more than 2 million times, too many to keep: test a shorter time, or use `mock.last`");
	return -1;
}

/* What went out on the UART since the last look. */
static char *mt_out;
static int64_t mt_out_n, mt_out_cap;

static void mt_sent(char c)
{
	mt_out = mt_grow(mt_out, mt_out_n, &mt_out_cap, 1);
	mt_out[mt_out_n++] = c;
}

int64_t kl_mock_output_len(void)
{
	return mt_out_n;
}

void kl_mock_output(char *p)
{
	if (mt_out_n)
		memcpy(p, mt_out, (size_t)mt_out_n);
	mt_out_n = 0;
}

/* A byte the program wrote to TX_DATA, sent at that moment. */
static int mt_raw;
static void mt_send(char c)
{
	mt_sent(c);
	mt_raw = 1;
	out(1, &c, 1);
	mt_raw = 0;
}

/* `print` of the program: each byte waits for the transmitter. */
static void mt_stdout(const char *p, int64_t n)
{
	if (mt_watching() || mt_raw)
		return;
	for (int64_t k = 0; k < n; k++) {
		for (int b = p[k] == '\n' ? 2 : 1; b > 0; b--) {
			while (mock_cycles < mock_tx_free)
				mt_to(mock_tx_free);
			mock_tx_free = mock_cycles + MOCK_UART_BYTE_CYCLES;
		}
		mt_sent(p[k]);
	}
}

/* ---- what the test does to the program ---- */

/* The bytes typed and still on the wire, one each MOCK_RX_GAP; one that
 * finds the FIFO full is lost, as on the board. (KL_MMIO_MOCK's `uart=`
 * waits for room, as ever.) */
struct mt_typed {
	uint64_t at;
	uint8_t c;
};
static struct mt_typed *mt_typing;
static int64_t mt_typing_n, mt_typing_cap, mt_typing_at;
static uint64_t mt_lost_typed;

static void mt_receive(void)
{
	for (;;) {
		size_t held = mock_rx_in - mock_rx_at;
		int script = mock_rx_in < mock_rx_n && held < MOCK_UART_FIFO && mock_cycles >= mock_rx_due;
		int typed = mt_typing_at < mt_typing_n && mock_cycles >= mt_typing[mt_typing_at].at;
		if (script && !(typed && mt_typing[mt_typing_at].at < mock_rx_due)) {
			mock_rx_in++;
			mock_rx_due += MOCK_RX_GAP;
		} else if (typed) {
			uint8_t c = mt_typing[mt_typing_at++].c;
			if (held >= MOCK_UART_FIFO) {
				mt_lost_typed++;
				continue;
			}
			uint8_t *rx = realloc(mock_rx, mock_rx_n + 1);
			if (!rx)
				mt_fail("out of memory");
			mock_rx = rx;
			memmove(rx + mock_rx_in + 1, rx + mock_rx_in, mock_rx_n - mock_rx_in);
			rx[mock_rx_in++] = c;
			mock_rx_n++;
		} else {
			return;
		}
	}
}

void kl_mock_type(const uint8_t *p, int64_t n)
{
	uint64_t at = mock_cycles;
	mt_receive();
	if (mock_rx_in < mock_rx_n) {
		/* After what `uart=` still types. */
		uint64_t script = mock_rx_due + (mock_rx_n - mock_rx_in - 1) * (uint64_t)MOCK_RX_GAP;
		if (script > at)
			at = script;
	}
	if (mt_typing_n && mt_typing[mt_typing_n - 1].at > at)
		at = mt_typing[mt_typing_n - 1].at;
	for (int64_t k = 0; k < n; k++) {
		mt_typing = mt_grow(mt_typing, mt_typing_n, &mt_typing_cap, sizeof *mt_typing);
		at += MOCK_RX_GAP;
		mt_typing[mt_typing_n++] = (struct mt_typed){ at, p[k] };
	}
}

/* Bytes lost: 0 sent while the transmitter was busy, 1 typed with the
 * FIFO full. */
int64_t kl_mock_lost(int64_t typed)
{
	mt_receive();
	return (int64_t)(typed ? mt_lost_typed : mt_lost_sent);
}

/* The bits `mask` of the register at `addr` read as `v`'s from now on. */
void kl_mock_set(uint64_t addr, uint64_t mask, uint64_t v, const char *name, int64_t name_len)
{
	int i = mock_index(addr);
	if (!mock_regs[i].set) {
		switch (addr) {
		case MOCK_UART_RX:
		case MOCK_UART_STATUS:
			mt_panic("`", name, name_len, "` can't be set: the mock works it out from what is sent and typed (`mock.type_text`)");
		case MOCK_TIMER_PERIOD:
		case MOCK_TIMER_COUNT:
		case MOCK_INT_PENDING:
		case MOCK_CLOCK_MS:
			mt_panic("`", name, name_len, "` can't be set: it follows the mock's clock (`mock.run_for`)");
		default: {
			int plain;
			uint64_t now = mock_model_read(i, addr, &plain);
			if (!plain)
				mock_regs[i].value = now;
		}
		}
	}
	for (int k = 0; k < mock_script_n; k++)
		if (mock_script[k].addr == addr)
			mock_script[k].done = 1;
	mock_regs[i].set = 1;
	mock_regs[i].value = (mock_regs[i].value & ~mask) | (v & mask);
}

/* The test's looks at registers while the program is paused: they change
 * nothing. A loop of them would never end. */
#define MT_LOOKS 100000
static uint64_t mt_look(uint64_t addr)
{
	if (++mt_looks > MT_LOOKS) {
		if (mt_outside)
			mt_fail("a closure given to `mock.after` has read registers 100,000 times: the clock stands still for it, so it can't wait for one");
		mt_fail("the test has read registers 100,000 times since the program was paused, and the clock stands still: wait with `mock.run_until`");
	}
	int i = mock_index(addr);
	if (addr == MOCK_UART_RX && !mock_regs[i].set) {
		mt_receive();
		return mock_rx_at < mock_rx_in ? mock_rx[mock_rx_at] : 0;
	}
	if (addr == MOCK_CLOCK_MS && !mock_regs[i].set)
		return mock_cycles / MOCK_MS;
	int plain;
	uint64_t v = mock_model_read(i, addr, &plain);
	return plain ? mock_regs[i].value : v;
}

static uint64_t mt_cycles(int64_t us)
{
	if (us < 0)
		mt_fail("a time can't be negative");
	return (uint64_t)us > UINT64_MAX / MOCK_ACCESS ? UINT64_MAX : (uint64_t)us * MOCK_ACCESS;
}

int64_t kl_mock_now(void)
{
	return (int64_t)(mock_cycles / MOCK_ACCESS);
}

void kl_mock_after(int64_t us, const struct kl_event *e)
{
	uint64_t at = mt_plus(mt_cycles(us));
	mt_events = mt_grow(mt_events, mt_event_n, &mt_event_cap, sizeof *mt_events);
	int64_t k = mt_event_n++;
	for (; k > 0 && mt_events[k - 1].at > at; k--)
		mt_events[k] = mt_events[k - 1];
	mt_events[k] = (struct mt_event){ at, *e };
}

/* ---- the program and the test take turns ---- */

/* The program mock.start started runs on a thread of its own, and one of
 * the two waits while the other runs: `mt_side` says which, `mt_lock` with
 * `mt_turn` hands over. Each keeps its last register access's place and
 * (checked builds) where its stack begins. */
static pthread_mutex_t mt_lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t mt_turn = PTHREAD_COND_INITIALIZER;
static struct kl_event mt_main;
#define MT_STACK (8u << 20)

/* `side` runs from now on; back when it is this thread's turn again. */
static void mt_switch(int side)
{
	int me = mt_side, e = errno;
	const struct kl_loc *loc = mt_loc;
#ifdef KL_CHECKED
	uint64_t lo = kl_stack_lo;
#endif
	pthread_mutex_lock(&mt_lock);
	mt_side = side;
	pthread_cond_broadcast(&mt_turn);
	while (mt_side != me)
		pthread_cond_wait(&mt_turn, &mt_lock);
	pthread_mutex_unlock(&mt_lock);
#ifdef KL_CHECKED
	kl_stack_lo = lo;
#endif
	mt_loc = loc;
	errno = e;
}

/* The program's time is up: the test goes on, until it gives more. */
static void mt_hand_over(void)
{
	mt_switch(MT_WATCHER);
}

/* A program that computes without end never moves the clock, and the test
 * would never get its turn: after 3 s of the processor's time without a
 * change of the clock it is stopped. (Each second of it, in the program's
 * thread.) */
#define MT_STUCK 3
static void mt_tick(int sig)
{
	static uint64_t last;
	static int n;
	(void)sig;
	if (mt_side != MT_PROGRAM || mt_outside || mock_cycles != last) {
		last = mock_cycles;
		n = 0;
		return;
	}
	if (++n < MT_STUCK)
		return;
	mt_stuck = 1; /* in a signal: kl_exit takes care */
	kl_in_handler = 1;
	mt_fail("the program has computed for 3 s since it was here, without using a register or waiting, so the mock's clock stands still: wait with `wait until`");
}

/* The program ran out of its stack: its thread has a small one for this. */
static uintptr_t mt_stack_lo;
static void mt_fault(int sig, siginfo_t *si, void *ctx)
{
	uintptr_t at = (uintptr_t)si->si_addr;
	(void)ctx;
	if (mt_side == MT_PROGRAM && at >= mt_stack_lo - 65536 && at < mt_stack_lo + 65536) {
		mt_stuck = 1; /* in a signal: kl_exit takes care */
		kl_in_handler = 1;
		mt_fail("the program has used up its stack (8 MiB in a test): a function that calls itself without end?");
	}
	signal(sig, SIG_DFL); /* (It faults again.) */
}

static void *mt_program(void *arg)
{
	static char small[65536];
	stack_t st;
	memset(&st, 0, sizeof st);
	st.ss_sp = small;
	st.ss_size = sizeof small;
	sigaltstack(&st, NULL);
	mt_stack_lo = (uintptr_t)&arg - MT_STACK;
#ifdef KL_CHECKED
	kl_stack_lo = (uintptr_t)&arg - (MT_STACK - 65536);
#endif
	sigset_t s;
	sigemptyset(&s);
	sigaddset(&s, SIGVTALRM);
	pthread_mutex_lock(&mt_lock);
	while (mt_side != MT_PROGRAM)
		pthread_cond_wait(&mt_turn, &mt_lock);
	pthread_mutex_unlock(&mt_lock);
#ifdef KL_CHECKED
	kl_stack_lo = (uintptr_t)&arg - (MT_STACK - 65536);
#endif
	pthread_sigmask(SIG_UNBLOCK, &s, NULL);
	mt_main.run(mt_main.closure);
	pthread_sigmask(SIG_BLOCK, &s, NULL);
	pthread_mutex_lock(&mt_lock);
	mt_done = 1;
	mt_side = MT_WATCHER;
	pthread_cond_broadcast(&mt_turn);
	pthread_mutex_unlock(&mt_lock);
	st.ss_flags = SS_DISABLE; /* (AddressSanitizer frees the one it finds.) */
	sigaltstack(&st, NULL);
	return NULL;
}

/* mock.start: the program is ready to run `e`, and does in the next
 * mock.run_for. */
void kl_mock_start(const struct kl_event *e)
{
	if (mt_outside)
		mt_fail("a closure given to `mock.after` can't call `mock.start`: the test does");
	if (mt_side != MT_TEST)
		mt_fail("this test has started its program already: a test starts one");
	if (kl_in_handler || !mt_irq)
		mt_fail("`mock.start` can't be called in `critical` or a handler");
	mt_main = *e;
	mt_side = MT_WATCHER;
	sigset_t s;
	sigemptyset(&s);
	sigaddset(&s, SIGVTALRM);
	pthread_sigmask(SIG_BLOCK, &s, NULL);
	struct sigaction act;
	memset(&act, 0, sizeof act);
	act.sa_handler = mt_tick;
	act.sa_flags = SA_RESTART;
	sigaction(SIGVTALRM, &act, NULL);
	act.sa_handler = NULL;
	act.sa_sigaction = mt_fault;
	act.sa_flags = SA_SIGINFO | SA_ONSTACK;
	sigaction(SIGSEGV, &act, NULL);
	sigaction(SIGBUS, &act, NULL);
	struct itimerval second = { { 1, 0 }, { 1, 0 } };
	setitimer(ITIMER_VIRTUAL, &second, NULL);
	pthread_attr_t a;
	pthread_t t;
	pthread_attr_init(&a);
	pthread_attr_setstacksize(&a, MT_STACK);
	pthread_attr_setdetachstate(&a, PTHREAD_CREATE_DETACHED);
	if (pthread_create(&t, &a, mt_program, NULL) != 0)
		mt_fail("can't make a thread for the program");
	pthread_attr_destroy(&a);
}

#ifdef KL_LEAK_CHECK
/* What a paused program and closures that never ran own isn't a leak. */
static int mt_unfinished(void)
{
	return mt_on && (mt_event_n > 0 || (mt_side != MT_TEST && !mt_done));
}
#endif

/* mock.run_for: `us` microseconds pass. (0, always: lib/mock.kl.) */
int64_t kl_mock_run_for(int64_t us)
{
	if (mt_outside)
		mt_fail("a closure given to `mock.after` can't call `mock.run_for`: it runs while time passes");
	if (kl_in_handler || !mt_irq)
		mt_fail("`mock.run_for` can't be called in `critical` or a handler");
	if (mt_side == MT_PROGRAM)
		mt_fail("the program can't call `mock.run_for`: the test gives it time");
	uint64_t end = mt_plus(mt_cycles(us));
	if (mt_side == MT_TEST && !mt_used && !mt_handler_n && !mt_event_n && !mt_typing_n)
		mt_fail("nothing is running: start the program with `mock.start(main)`");
	mt_looks = mt_polls = 0;
	mt_limit = end;
	if (mt_side == MT_WATCHER && !mt_done)
		mt_switch(MT_PROGRAM);
	/* (The test is the program, or its program has returned.) */
	mt_to(end);
	mt_limit = UINT64_MAX;
	return 0;
}

/* A test on mock time begins; `loc` is its declaration. */
void kl_mock_begin(const struct kl_loc *loc)
{
	mt_loc = loc;
	mt_on = 1;
	mock_uart_used = 1; /* CLOCK_MS is the clock from the start */
}
#endif
