/* C's side of tests/run/ffi_memory: memory C owns, given to Kl as raw
 * pointers; C strings both ways. */
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

static int64_t table[4] = { 10, 20, 30, 40 };

/* A pointer into C's static data. */
int64_t *c_table(void) { return table; }

/* C's heap: Kl fills it, C sums it, C frees it. */
int64_t *c_alloc(int64_t n) { return calloc((size_t)n, sizeof(int64_t)); }
int64_t c_sum(const int64_t *p, int64_t n)
{
	int64_t s = 0;
	for (int64_t i = 0; i < n; i++)
		s += p[i];
	return s;
}
void c_free(void *p) { free(p); }

/* C strings: a static one, one built in a caller's buffer, and one C
 * reads (its length, and whether it is NUL-terminated where C expects). */
const char *c_greeting(void) { return "hello from C"; }
void c_upper(const char *in, char *out, int64_t cap)
{
	int64_t i = 0;
	for (; in[i] && i < cap - 1; i++)
		out[i] = (in[i] >= 'a' && in[i] <= 'z') ? (char)(in[i] - 32) : in[i];
	out[i] = 0;
}
int64_t c_strlen(const char *s) { return (int64_t)strlen(s); }
const char *c_null(void) { return NULL; }
