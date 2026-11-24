/* Milestone H review (F1): C's atomics, which on KlaussCPU are calls of
 * __sync_* (bare metal: klausscpu-runtime's src/atomic.c, linked with a
 * program's C files). */
#include <stdint.h>

static uint32_t n;
static uint8_t flag;

uint32_t bump(void)
{
	return __atomic_fetch_add(&n, 1, __ATOMIC_SEQ_CST) + 1;
}

uint32_t take_flag(void)
{
	uint8_t expected = 0;
	return __atomic_compare_exchange_n(&flag, &expected, 1, 0, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST);
}
