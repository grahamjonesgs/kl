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

/* Where a panic happened: a constant emitted by klc for each check site. */
struct kl_loc {
	const char *file;
	int64_t file_len;
	int64_t line;
	int64_t col;
};

void kl_print_str(const char *p, int64_t len)
{
	fwrite(p, 1, (size_t)len, stdout);
}

void kl_print_i64(int64_t v)
{
	printf("%" PRId64, v);
}

void kl_print_u64(uint64_t v)
{
	printf("%" PRIu64, v);
}

void kl_print_bool(int64_t b)
{
	fputs(b ? "true" : "false", stdout);
}

/* "panic at file:line:col: " on stderr, after flushing what was printed. */
static void panic_head(const struct kl_loc *loc)
{
	fflush(stdout);
	fprintf(stderr, "panic at %.*s:%" PRId64 ":%" PRId64 ": ",
		(int)loc->file_len, loc->file, loc->line, loc->col);
}

_Noreturn static void kl_exit(int code);

/* Panics exit with status 101, as Rust programs do. */
_Noreturn static void panic_exit(void)
{
	fflush(stderr);
	kl_exit(101);
}

_Noreturn void kl_panic(const char *msg, int64_t len, const struct kl_loc *loc)
{
	panic_head(loc);
	fprintf(stderr, "%.*s\n", (int)len, msg);
	panic_exit();
}

_Noreturn void kl_panic_bounds(int64_t index, int64_t len, int64_t index_signed,
			       const struct kl_loc *loc)
{
	panic_head(loc);
	if (index_signed)
		fprintf(stderr, "index out of bounds: the len is %" PRId64
			" but the index is %" PRId64 "\n", len, index);
	else
		fprintf(stderr, "index out of bounds: the len is %" PRId64
			" but the index is %" PRIu64 "\n", len, (uint64_t)index);
	panic_exit();
}

/* Print a bound: signed or unsigned, as its Kl type was. */
static void print_bound(int64_t v, int is_signed)
{
	if (is_signed)
		fprintf(stderr, "%" PRId64, v);
	else
		fprintf(stderr, "%" PRIu64, (uint64_t)v);
}

/* signed_flags: bit 0 when lo has a signed type, bit 1 when hi has. */
_Noreturn void kl_panic_slice(int64_t lo, int64_t hi, int64_t len,
			      int64_t signed_flags, const struct kl_loc *loc)
{
	panic_head(loc);
	if ((uint64_t)lo > (uint64_t)hi) {
		fputs("slice index starts at ", stderr);
		print_bound(lo, signed_flags & 1);
		fputs(" but ends at ", stderr);
		print_bound(hi, signed_flags & 2);
	} else {
		fputs("range end index ", stderr);
		print_bound(hi, signed_flags & 2);
		fprintf(stderr, " out of range for slice of length %" PRId64, len);
	}
	fputc('\n', stderr);
	panic_exit();
}

_Noreturn void kl_panic_null(const struct kl_loc *loc)
{
	panic_head(loc);
	fputs("null pointer dereference\n", stderr);
	panic_exit();
}

_Noreturn void kl_panic_call_null(const struct kl_loc *loc)
{
	panic_head(loc);
	fputs("call of a null function value\n", stderr);
	panic_exit();
}

/* A match found a tag that is no variant's (only zeroed memory, from
 * alloc, can hold one). */
_Noreturn void kl_panic_tag(int64_t tag, int64_t tag_signed, const char *name,
			    int64_t name_len, const struct kl_loc *loc)
{
	panic_head(loc);
	if (tag_signed)
		fprintf(stderr, "enum `%.*s` has no variant with the value %" PRId64 "\n",
			(int)name_len, name, tag);
	else
		fprintf(stderr, "enum `%.*s` has no variant with the value %" PRIu64 "\n",
			(int)name_len, name, (uint64_t)tag);
	panic_exit();
}

/* ---- the heap ------------------------------------------------------- */

static int64_t n_allocs, n_frees;

#ifdef KL_LEAK_CHECK
static void leak_report(void)
{
	fflush(stdout);
	fprintf(stderr, "leak check: %" PRId64 " allocations outstanding (%" PRId64
		" allocated, %" PRId64 " freed)\n",
		n_allocs - n_frees, n_allocs, n_frees);
}
#endif

#ifdef KL_MMIO_MOCK
static void mock_init(void);
#endif

/* Exit with `code`. On bare metal picolibc's exit doesn't run atexit
 * handlers, so the leak report is made here. */
_Noreturn static void kl_exit(int code)
{
#if defined(KL_BAREMETAL) && defined(KL_LEAK_CHECK)
	leak_report();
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
	fprintf(stderr, "%s\n", msg);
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
 */
#include <errno.h>
#include <fcntl.h>
#include <sys/ioctl.h>

struct klmmio_access {
	uint64_t addr;
	uint64_t value;
};

#define KLMMIO_DEVICE "/dev/klausscpu-mmio"
#define KLMMIO_READ _IOWR(0xC1, 0, struct klmmio_access)
#define KLMMIO_WRITE _IOW(0xC1, 1, struct klmmio_access)

static int mmio_fd = -1;

_Noreturn static void mmio_fail(const char *verb, uint64_t addr, const char *name,
				int64_t name_len, const char *why,
				const struct kl_loc *loc)
{
	panic_head(loc);
	fprintf(stderr, "can't %s %.*s (0x%" PRIx64 "): %s\n", verb,
		(int)name_len, name, addr, why);
	panic_exit();
}

static void mmio_open(const char *verb, uint64_t addr, const char *name,
		      int64_t name_len, const struct kl_loc *loc)
{
	if (mmio_fd >= 0)
		return;
	mmio_fd = open(KLMMIO_DEVICE, O_RDWR | O_CLOEXEC);
	if (mmio_fd >= 0)
		return;
	int e = errno;
	char why[200];
	if (e == ENOENT || e == ENODEV || e == ENXIO)
		snprintf(why, sizeof why, "there is no " KLMMIO_DEVICE
			 " (hardware access needs the board's Linux with the klausscpu-mmio driver)");
	else if (e == EACCES || e == EPERM)
		snprintf(why, sizeof why, KLMMIO_DEVICE
			 ": permission denied (hardware access needs root)");
	else
		snprintf(why, sizeof why, KLMMIO_DEVICE ": %s", strerror(e));
	mmio_fail(verb, addr, name, name_len, why, loc);
}

static void mmio_error(const char *verb, uint64_t addr, const char *name,
		       int64_t name_len, const struct kl_loc *loc)
{
	int e = errno;
	char why[200];
	if (e == EPERM)
		snprintf(why, sizeof why, "the klausscpu-mmio driver doesn't allow it");
	else
		snprintf(why, sizeof why, KLMMIO_DEVICE ": %s", strerror(e));
	mmio_fail(verb, addr, name, name_len, why, loc);
}

uint64_t kl_mmio_read(uint64_t addr, const char *name, int64_t name_len,
		      const struct kl_loc *loc)
{
	mmio_open("read", addr, name, name_len, loc);
	struct klmmio_access a = { addr, 0 };
	if (ioctl(mmio_fd, KLMMIO_READ, &a) != 0)
		mmio_error("read", addr, name, name_len, loc);
	return a.value;
}

void kl_mmio_write(uint64_t addr, uint64_t value, const char *name,
		   int64_t name_len, const struct kl_loc *loc)
{
	mmio_open("write", addr, name, name_len, loc);
	struct klmmio_access a = { addr, value };
	if (ioctl(mmio_fd, KLMMIO_WRITE, &a) != 0)
		mmio_error("write", addr, name, name_len, loc);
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
 */
#define MOCK_REGS 512
static struct {
	uint64_t addr;
	uint64_t value;
} mock_regs[MOCK_REGS];
static int mock_n;
static FILE *mock_log;
static const char *mock_prefix = "";

static uint64_t *mock_reg(uint64_t addr)
{
	for (int i = 0; i < mock_n; i++)
		if (mock_regs[i].addr == addr)
			return &mock_regs[i].value;
	if (mock_n == MOCK_REGS) {
		fprintf(stderr, "kl mmio mock: more than %d registers\n", MOCK_REGS);
		exit(102);
	}
	mock_regs[mock_n].addr = addr;
	mock_regs[mock_n].value = 0;
	return &mock_regs[mock_n++].value;
}

static void mock_init(void)
{
	const char *path = getenv("KL_MMIO_LOG");
	mock_log = path && *path ? fopen(path, "w") : NULL;
	if (!mock_log) {
		mock_log = stderr;
		mock_prefix = "mmio: ";
	}
	const char *init = getenv("KL_MMIO_MOCK");
	while (init && *init) {
		char *end;
		uint64_t addr = strtoull(init, &end, 0);
		if (*end != '=') {
			fprintf(stderr, "kl mmio mock: bad KL_MMIO_MOCK (want ADDR=VALUE,...)\n");
			exit(102);
		}
		uint64_t value = strtoull(end + 1, &end, 0);
		*mock_reg(addr) = value;
		init = *end == ',' ? end + 1 : end;
	}
}

uint64_t kl_mmio_read(uint64_t addr, const char *name, int64_t name_len,
		      const struct kl_loc *loc)
{
	(void)loc;
	uint64_t *r = mock_reg(addr);
	uint64_t v = *r;
	if (addr == 0xf00f0040u || addr == 0xf00f0038u)
		*r += 1;
	fflush(stdout);
	fprintf(mock_log, "%sread  %.*s @0x%" PRIx64 " -> 0x%" PRIx64 "\n",
		mock_prefix, (int)name_len, name, addr, v);
	fflush(mock_log);
	return v;
}

void kl_mmio_write(uint64_t addr, uint64_t value, const char *name,
		   int64_t name_len, const struct kl_loc *loc)
{
	(void)loc;
	*mock_reg(addr) = value;
	fflush(stdout);
	fprintf(mock_log, "%swrite %.*s @0x%" PRIx64 " = 0x%" PRIx64 "\n",
		mock_prefix, (int)name_len, name, addr, value);
	fflush(mock_log);
}
#endif
