/* C's side of tests/run/ffi_ext: each function takes the narrow argument
 * as the register it arrives in, as wide as the C ABI promises it is
 * extended (x86_64 and Apple's AArch64: 32 bits; KlaussCPU: 64), and gives back what it saw.
 * If klc dropped a signext or zeroext, the garbage above the narrow value
 * (Kl makes it from a wide one with `as`) would show. */
#include <stdint.h>

#if defined __x86_64__ || defined __APPLE__
#define WIDE_32
typedef int32_t wide;
#else
typedef int64_t wide;
#endif

int64_t seen_i8(wide x) { return x; }
int64_t seen_u8(wide x) { return x; }
int64_t seen_i16(wide x) { return x; }
int64_t seen_u16(wide x) { return x; }
int64_t seen_bool(wide x) { return x; }
/* An int is extended on KlaussCPU only (sign-extended even unsigned). */
int64_t seen_i32(int64_t x)
{
#ifdef WIDE_32
	return (int32_t)x;
#else
	return x;
#endif
}
int64_t seen_u32(int64_t x)
{
#ifdef WIDE_32
	return (uint32_t)x;
#else
	return x;
#endif
}
