/* C's side of tests/run/ffi_unnamed_bits: structs with unnamed bitfields, which C's ABIs don't
 * count as a value: x86_64 gives an eightbyte with nothing else in it no register, and on
 * AArch64 a struct with one isn't a homogeneous floating-point aggregate. The `int` after each
 * struct shows a register too many or too few. */
#include <stdint.h>

typedef struct { double x; uint32_t : 5; } After;
typedef struct { uint64_t : 40; double x; } Before;
typedef struct { uint64_t : 40; int64_t n; } BeforeInt;
typedef struct { double a[2]; uint64_t : 40; } Three;
typedef union { uint32_t : 14; double q; } Un;
typedef struct { uint64_t : 40; } Only;
typedef struct { uint64_t : 64; uint64_t : 64; uint64_t : 64; uint64_t : 64; uint64_t : 64; } OnlyBig;
typedef struct { Only o; double x; } Nested;

After after(After a, int k) { a.x += k; return a; }
Before before(Before a, int k) { a.x += k; return a; }
BeforeInt before_int(BeforeInt a, int k) { a.n += k; return a; }
Three three(Three a, int k) { a.a[0] += k; a.a[1] -= k; return a; }
Un un(Un a, int k) { a.q += k; return a; }
Nested nested(Nested a, int k) { a.x += k; return a; }
int only(Only a, int k) { (void)a; return k; }
int only_big(OnlyBig a, int k) { (void)a; return k; }
Only give_only(int k, int *out) { Only o = {}; *out = k; return o; }

After kl_after(After, int);
Before kl_before(Before, int);
BeforeInt kl_before_int(BeforeInt, int);
Three kl_three(Three, int);
Un kl_un(Un, int);
Nested kl_nested(Nested, int);
int kl_only(Only, int);
int kl_only_big(OnlyBig, int);
Only kl_give_only(int, int *);

/* C calls Kl: a bit for each wrong answer. */
int c_calls(void)
{
	int bad = 0, out = 0;
	bad |= (kl_after((After){ .x = 1.5 }, 7).x != 8.5) << 0;
	bad |= (kl_before((Before){ .x = 1.5 }, 7).x != 8.5) << 1;
	bad |= (kl_before_int((BeforeInt){ .n = -9 }, 7).n != -2) << 2;
	Three t = kl_three((Three){ .a = { 2.5, 3.5 } }, 7);
	bad |= (t.a[0] != 9.5 || t.a[1] != -3.5) << 3;
	bad |= (kl_un((Un){ .q = 1.5 }, 7).q != 8.5) << 4;
	bad |= (kl_nested((Nested){ .x = 1.5 }, 7).x != 8.5) << 5;
	Only o = {};
	OnlyBig b = {};
	bad |= (kl_only(o, 7) != 7) << 6;
	bad |= (kl_only_big(b, 7) != 7) << 7;
	kl_give_only(7, &out);
	bad |= (out != 7) << 8;
	return bad;
}
