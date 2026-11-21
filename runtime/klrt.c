/*
 * klrt: the Kl runtime, linked into every Kl program by klc.
 *
 * Small and libc-based. Generated code calls these functions with i64 and
 * pointer arguments only, so the C ABI's sign/zero extension rules for
 * narrower integers never come into play (on any target).
 *
 * Built with -DKL_LEAK_CHECK (klc --leak-check), it counts the heap blocks
 * the program allocates and frees and reports the difference at exit.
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

/* Called first thing by main. */
void kl_rt_init(void)
{
#ifdef KL_LEAK_CHECK
	atexit(leak_report);
#endif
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
