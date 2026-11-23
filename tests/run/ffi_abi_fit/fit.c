/* C's side of tests/run/ffi_abi_fit (from the review of milestone F). */
#include <stdint.h>
struct S16 { int64_t a, b; };
struct S8 { int32_t a, b; };
int64_t fit2(int64_t a, int64_t b, int64_t c, int64_t d, struct S16 s, int64_t t) { return a + b + c + d + s.a * 100 + s.b * 1000 + t * 10000; }
int64_t fit1(int64_t a, int64_t b, int64_t c, int64_t d, int64_t e, struct S8 s, int64_t t) { return a + b + c + d + e + s.a * 100 + s.b * 1000 + t * 10000; }
int64_t kfit2(int64_t a, int64_t b, int64_t c, int64_t d, struct S16 s, int64_t t);
int64_t kfit1(int64_t a, int64_t b, int64_t c, int64_t d, int64_t e, struct S8 s, int64_t t);
int64_t drive(void) { return kfit2(1, 2, 3, 4, (struct S16){ 5, 6 }, 7) + kfit1(1, 2, 3, 4, 5, (struct S8){ 6, 7 }, 8); }
