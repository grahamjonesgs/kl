/*
 * klrt: the Kl runtime, linked into every Kl program by klc.
 *
 * Small and libc-based. Generated code calls these functions with i64 and
 * pointer arguments only, so the C ABI's sign/zero extension rules for
 * narrower integers never come into play (on any target).
 */
#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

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

/* Panics exit with status 101, as Rust programs do. */
_Noreturn static void panic_exit(void)
{
	fflush(stderr);
	exit(101);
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

_Noreturn void kl_panic_slice(int64_t lo, int64_t hi, int64_t len,
			      const struct kl_loc *loc)
{
	panic_head(loc);
	if ((uint64_t)lo > (uint64_t)hi)
		fprintf(stderr, "slice index starts at %" PRId64
			" but ends at %" PRId64 "\n", lo, hi);
	else
		fprintf(stderr, "range end index %" PRId64
			" out of range for slice of length %" PRId64 "\n", hi, len);
	panic_exit();
}
