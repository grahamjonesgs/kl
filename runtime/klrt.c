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
 * Device registers (K4): on bare metal (-DKL_BAREMETAL) klc's code accesses
 * them itself. Hosted, it calls kl_mmio_read / kl_mmio_write here, built
 * either for the board's Linux (-DKL_MMIO_LINUX: /dev/klausscpu-mmio) or as
 * a mock for tests on the PC (-DKL_MMIO_MOCK: a register file in memory).
 */
#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#ifndef KL_BAREMETAL
#include <errno.h>
#include <signal.h>
#include <sys/time.h>
#include <unistd.h>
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

static void out(int fd, const char *p, int64_t n)
{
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

/* "panic at file:line:col: " on stderr, after what was printed. */
static void panic_head(const struct kl_loc *loc)
{
	flush_stdout();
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
_Noreturn static void panic_exit(void)
{
	kl_exit(101);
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

/* signed_flags: bit 0 when lo has a signed type, bit 1 when hi has. */
_Noreturn void kl_panic_slice(int64_t lo, int64_t hi, int64_t len,
			      int64_t signed_flags, const struct kl_loc *loc)
{
	panic_head(loc);
	if ((uint64_t)lo > (uint64_t)hi) {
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
 *   to turn off (the calls do nothing).
 */
#ifdef KL_BAREMETAL
int64_t kl_irq_disable(void)
{
	return __builtin_klausscpu_di();
}

void kl_irq_restore(int64_t on)
{
	__builtin_klausscpu_ei(on);
}

void kl_irq_wait(int64_t on)
{
	/* Interrupts were already off (the code runs in a handler, or in a
	 * critical section): no handler can run, so don't sleep. */
	if (on)
		__asm__ volatile("wait" ::: "memory");
}
#else
static void alarm_set(sigset_t *s)
{
	sigemptyset(s);
	sigaddset(s, SIGALRM);
}

int64_t kl_irq_disable(void)
{
	if (!kl_signals)
		return 0;
	sigset_t s, old;
	alarm_set(&s);
	sigprocmask(SIG_BLOCK, &s, &old);
	return !sigismember(&old, SIGALRM);
}

void kl_irq_restore(int64_t on)
{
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
	sigset_t cur;
	sigprocmask(SIG_SETMASK, NULL, &cur);
	sigdelset(&cur, SIGALRM);
	sigsuspend(&cur); /* returns after the handler ran, SIGALRM blocked again */
}

static void (*every_fn)(void);

/* The `every` body runs in the signal handler. errno is the interrupted
 * code's: the body's system calls (write, ioctl) mustn't change it. */
static void every_signal(int sig)
{
	(void)sig;
	int e = errno;
	kl_in_handler = 1;
	every_fn();
	kl_in_handler = 0;
	errno = e;
}

/* Stop the timer (at exit, so that the body doesn't run while the
 * program ends). */
static void every_stop(void)
{
	struct itimerval zero;
	memset(&zero, 0, sizeof zero);
	setitimer(ITIMER_REAL, &zero, NULL);
	sigset_t s;
	alarm_set(&s);
	sigprocmask(SIG_BLOCK, &s, NULL);
}

/* `every MS ms { body }`: called by main before the program starts. The
 * body runs from SIGALRM, every MS ms (the first time MS ms from now).
 * While it runs, SIGALRM is blocked, so it doesn't nest. */
void kl_every_start(int64_t ms, void (*body)(void))
{
	every_fn = body;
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
#endif

/* ---- the heap ------------------------------------------------------- */

static int64_t n_allocs, n_frees;

#ifdef KL_LEAK_CHECK
static void leak_report(void)
{
	flush_stdout();
	out_str(2, "leak check: ");
	out_i64(2, n_allocs - n_frees);
	out_str(2, " allocations outstanding (");
	out_i64(2, n_allocs);
	out_str(2, " allocated, ");
	out_i64(2, n_frees);
	out_str(2, " freed)\n");
}
#endif

#ifdef KL_MMIO_MOCK
static void mock_init(void);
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

_Noreturn static void panic_msg(const char *msg, const struct kl_loc *loc)
{
	panic_head(loc);
	out_str(2, msg);
	out_str(2, "\n");
	panic_exit();
}

/* n zeroed elements of `size` bytes: alloc(T) and alloc([]T, n). */
void *kl_alloc(int64_t n, int64_t size, const struct kl_loc *loc)
{
	if (n < 0)
		panic_msg("alloc with a negative length", loc);
	int64_t bytes;
	if (size < 0 || __builtin_mul_overflow(n, size, &bytes))
		panic_msg("out of memory", loc);
	/* At least one byte, so every alloc gives a distinct, freeable block. */
	void *p = calloc(1, bytes > 0 ? (size_t)bytes : 1);
	if (!p)
		panic_msg("out of memory", loc);
	n_allocs++;
	return p;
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

/* Make room for `extra` more elements of `size` bytes, doubling. */
void kl_dyn_reserve(struct kl_dyn *d, int64_t extra, int64_t size,
		    const struct kl_loc *loc)
{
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
	char *p = realloc(d->data, bytes > 0 ? (size_t)bytes : 1);
	if (!p)
		panic_msg("out of memory", loc);
	if (!d->data)
		n_allocs++;
	d->data = p;
	d->cap = cap;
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
	kl_dyn_reserve(s, total + 1, 1, loc);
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

#elif defined(KL_MMIO_MOCK)
/*
 * The mock, for tests on the PC: a register file in memory, all zero, and
 * a log of every access, one line each,
 *     write Board.leds @0xf0040000 = 0x5a5a
 *     read  Board.switches @0xf0040008 -> 0x0
 * to the file named by KL_MMIO_LOG, or else to stderr after "mmio: ".
 * KL_MMIO_MOCK="ADDR=VALUE,..." sets registers' initial values (the
 * switches, say). So that time passes, each read of CLOCK_MS (0xf00f0040)
 * or TIMER_COUNT (0xf00f0038) returns the register's value and then adds 1.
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
} mock_regs[MOCK_REGS];
static int mock_n;
static int mock_fd = 2;
static const char *mock_prefix = "";

_Noreturn static void mock_die(const char *msg)
{
	flush_stdout();
	out_str(2, msg);
	kl_exit(102);
}

static uint64_t *mock_reg(uint64_t addr)
{
	for (int i = 0; i < mock_n; i++)
		if (mock_regs[i].addr == addr)
			return &mock_regs[i].value;
	if (mock_n == MOCK_REGS)
		mock_die("kl mmio mock: more than 512 registers\n");
	mock_regs[mock_n].addr = addr;
	mock_regs[mock_n].value = 0;
	return &mock_regs[mock_n++].value;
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
		uint64_t addr = strtoull(init, &end, 0);
		if (*end != '=')
			mock_die("kl mmio mock: bad KL_MMIO_MOCK (want ADDR=VALUE,...)\n");
		uint64_t value = strtoull(end + 1, &end, 0);
		*mock_reg(addr) = value;
		init = *end == ',' ? end + 1 : end;
	}
}

/* One log line: PREFIX VERB NAME @ADDR SEP VALUE, in one write. */
static void mock_log(const char *verb, const char *name, int64_t name_len,
		     uint64_t addr, const char *sep, uint64_t v)
{
	char line[256];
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
	int64_t on = kl_irq_disable();
	int e = errno;
	uint64_t *r = mock_reg(addr);
	uint64_t v = *r;
	if (addr == 0xf00f0040u || addr == 0xf00f0038u)
		*r += 1;
	mock_log("read ", name, name_len, addr, " -> ", v);
	errno = e;
	kl_irq_restore(on);
	return v;
}

void kl_mmio_write(uint64_t addr, uint64_t value, const char *name,
		   int64_t name_len, const struct kl_loc *loc)
{
	(void)loc;
	int64_t on = kl_irq_disable();
	int e = errno;
	*mock_reg(addr) = value;
	mock_log("write", name, name_len, addr, " = ", value);
	errno = e;
	kl_irq_restore(on);
}
#endif
