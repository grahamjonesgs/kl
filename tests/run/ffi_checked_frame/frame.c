#include <stdint.h>
/* The address of a local of a C function that has returned (hidden from
 * the compiler's warning, which would otherwise see it). */
int64_t *c_dangling(int64_t v)
{
	volatile int64_t x = v;
	int64_t *volatile p = (int64_t *)&x;
	return p;
}
