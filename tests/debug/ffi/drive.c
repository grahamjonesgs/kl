/* C's side of tests/debug/ffi: it calls back into Kl. */
#include <stdint.h>

struct Pair { int64_t a, b; };
int64_t kl_step(struct Pair p, int64_t i);

int64_t c_drive(int64_t n)
{
	int64_t total = 0;
	for (int64_t i = 0; i < n; i++) {
		struct Pair p = { i, 10 * i };
		total += kl_step(p, i); // call
	}
	return total;
}

/* Counted by Kl (`extern var calls`, milestone Q2). */
int64_t calls;
