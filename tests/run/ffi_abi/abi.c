/* C's side of tests/run/ffi_abi/main.kl: every kind of value Kl passes to
 * C and back, compiled by the target's clang, so each crossing follows
 * the C ABI exactly as clang does. */
#include <stdbool.h>
#include <stdint.h>

/* Narrow integers arrive extended: widening them to 64 bits relies on it. */
int64_t widen_i8(int8_t x) { return x; }
int64_t widen_u8(uint8_t x) { return x; }
int64_t widen_i16(int16_t x) { return x; }
int64_t widen_u16(uint16_t x) { return x; }
int64_t widen_i32(int32_t x) { return x; }
int64_t widen_u32(uint32_t x) { return x; }
int64_t widen_bool(bool b) { return b ? 1 : 0; }
/* Narrow results, which C extends. */
int8_t neg_i8(int8_t x) { return (int8_t)-x; }
uint8_t inc_u8(uint8_t x) { return (uint8_t)(x + 1); }
int16_t neg_i16(int16_t x) { return (int16_t)-x; }
uint16_t inc_u16(uint16_t x) { return (uint16_t)(x + 1); }
uint32_t inc_u32(uint32_t x) { return x + 1; }
bool not_b(bool b) { return !b; }
int64_t sum8(int64_t a, int64_t b, int64_t c, int64_t d, int64_t e, int64_t f, int64_t g, int64_t h)
{
	return a + 2 * b + 3 * c + 4 * d + 5 * e + 6 * f + 7 * g + 8 * h;
}

/* Structs of every size up to 24 bytes, and some shapes. */
struct S1 { uint8_t a; };
struct S2 { uint8_t a; int8_t b; };
struct S3 { uint8_t a, b, c; };
struct S4 { int16_t a; uint16_t b; };
struct S5 { uint8_t a[5]; };
struct S6 { int16_t a, b, c; };
struct S7 { uint8_t a[7]; };
struct S8 { int32_t a, b; };
struct S9 { uint8_t a[9]; };
struct S12 { int32_t a, b, c; };
struct S16 { int64_t a, b; };
struct S24 { int64_t a, b, c; };
struct Pad { int64_t a; uint8_t b; };        /* 16 bytes, 7 of padding */
struct Flags { bool on; uint8_t level; int16_t delta; }; /* 4 bytes */
struct Inner { int16_t x, y; };
struct Nested { struct Inner in; int32_t z; uint8_t tag[3]; }; /* 12 bytes */
struct Ptrs { const char *p; int64_t n; };
struct Odd12 { int32_t a; uint16_t b; uint8_t c[6]; }; /* 12 bytes */

#define BUMP1(s, f) ((s).f = (s).f + 1)
struct S1 s1(struct S1 s) { s.a += 1; return s; }
struct S2 s2(struct S2 s) { s.a += 1; s.b -= 1; return s; }
struct S3 s3(struct S3 s) { s.a += 1; s.b += 2; s.c += 3; return s; }
struct S4 s4(struct S4 s) { s.a -= 1; s.b += 1; return s; }
struct S5 s5(struct S5 s) { for (int i = 0; i < 5; i++) s.a[i] *= 2; return s; }
struct S6 s6(struct S6 s) { s.a = -s.a; s.b = -s.b; s.c = -s.c; return s; }
struct S7 s7(struct S7 s) { for (int i = 0; i < 7; i++) s.a[i] += 10; return s; }
struct S8 s8(struct S8 s) { int32_t t = s.a; s.a = s.b; s.b = t; return s; }
struct S9 s9(struct S9 s) { for (int i = 0; i < 9; i++) s.a[i] += (uint8_t)i; return s; }
struct S12 s12(struct S12 s) { s.a += 100; s.b += 200; s.c += 300; return s; }
struct S16 s16(struct S16 s) { s.a *= 3; s.b *= 5; return s; }
struct S24 s24(struct S24 s) { s.a += s.c; s.b += s.c; s.c = 0; return s; }
struct Pad pad(struct Pad s) { s.a <<= 4; s.b ^= 0xFF; return s; }
struct Flags flags(struct Flags s) { s.on = !s.on; s.level += 1; s.delta *= -2; return s; }
struct Nested nested(struct Nested s) { s.in.x += s.in.y; s.z -= 1; s.tag[2] = 'z'; return s; }
struct Odd12 odd12(struct Odd12 s) { s.a = -s.a; s.b += 1; s.c[5] = 99; return s; }
int64_t ptrs(struct Ptrs s) { int64_t n = 0; for (int64_t i = 0; i < s.n; i++) n += s.p[i]; return n; }

/* Registers run out on x86_64: a struct that no longer fits goes on the
 * stack whole (byval), and the arguments after it still use what is left. */
int64_t late16(int64_t a, int64_t b, int64_t c, int64_t d, int64_t e, struct S16 s, int64_t f)
{
	return a + b + c + d + e + s.a * 1000 + s.b * 100000 + f * 10000000;
}
int64_t late8(int64_t a, int64_t b, int64_t c, int64_t d, int64_t e, int64_t f, struct S8 s, struct S12 t)
{
	return a + b + c + d + e + f + s.a * 100 + s.b * 1000 + t.a * 10000 + t.c * 100000;
}
/* The sret pointer takes a register too. */
struct S24 sret_late(int64_t a, int64_t b, int64_t c, int64_t d, struct S16 s, uint8_t k)
{
	struct S24 r = { a + b + c + d, s.a + s.b, k };
	return r;
}
/* Mixed: scalars around structs. */
struct S12 mix(int8_t a, struct S3 b, uint16_t c, struct S9 d, bool e, struct S24 f)
{
	struct S12 r = { a + b.c, c + d.a[8], (e ? 1 : 0) + (int32_t)f.c };
	return r;
}

/* The Kl functions C calls (export fn). */
int64_t kl_widen(int8_t a, uint8_t b, int16_t c, uint16_t d, int32_t e, uint32_t f, bool g);
int8_t kl_neg8(int8_t x);
uint16_t kl_u16(uint16_t x);
uint32_t kl_u32(uint32_t x);
bool kl_not(bool b);
struct S3 kl_s3(struct S3 s);
struct S8 kl_s8(struct S8 s);
struct S12 kl_s12(struct S12 s);
struct S16 kl_s16(struct S16 s);
struct S24 kl_s24(struct S24 s, int64_t k);
struct Pad kl_pad(struct Pad s);
struct Nested kl_nested(struct Nested s);
int64_t kl_late16(int64_t a, int64_t b, int64_t c, int64_t d, int64_t e, struct S16 s, int64_t f);
struct S24 kl_sret_late(int64_t a, int64_t b, int64_t c, int64_t d, struct S16 s, uint8_t k);
void kl_void(void);

/* What C got back from Kl, as text for Kl to print (C's printf and Kl's
 * print needn't share a buffer, on bare metal above all). */
static char out[1024];
static int at;

static void put(const char *s)
{
	while (*s && at < (int)sizeof out - 1)
		out[at++] = *s++;
}

static void num(int64_t v)
{
	char b[24];
	int n = 0;
	uint64_t u = v < 0 ? -(uint64_t)v : (uint64_t)v;
	do
		b[n++] = (char)('0' + u % 10);
	while ((u /= 10) != 0);
	if (v < 0)
		put("-");
	while (n > 0) {
		char c[2] = { b[--n], 0 };
		put(c);
	}
	put(" ");
}

const char *call_kl(void)
{
	put("kl_widen ");
	num(kl_widen(-5, 250, -3000, 65000, -70000, 4000000000u, true));
	put("\nkl_neg8 ");
	num(kl_neg8(7));
	num(kl_neg8(-128));
	put("\nkl_u16 ");
	num(kl_u16(65535));
	put("kl_u32 ");
	num(kl_u32(4294967295u));
	put("\nkl_not ");
	num(kl_not(true));
	num(kl_not(false));
	struct S3 a = kl_s3((struct S3){ 1, 2, 3 });
	put("\nkl_s3 ");
	num(a.a), num(a.b), num(a.c);
	struct S8 b = kl_s8((struct S8){ -1, 2 });
	put("\nkl_s8 ");
	num(b.a), num(b.b);
	struct S12 c = kl_s12((struct S12){ 1, 2, 3 });
	put("\nkl_s12 ");
	num(c.a), num(c.b), num(c.c);
	struct S16 d = kl_s16((struct S16){ 40000000000LL, -2 });
	put("\nkl_s16 ");
	num(d.a), num(d.b);
	struct S24 e = kl_s24((struct S24){ 1, 2, 3 }, 10);
	put("\nkl_s24 ");
	num(e.a), num(e.b), num(e.c);
	struct Pad f = kl_pad((struct Pad){ 7, 0x0F });
	put("\nkl_pad ");
	num(f.a), num(f.b);
	struct Nested g = kl_nested((struct Nested){ { 3, 4 }, 5, { 'a', 'b', 'c' } });
	put("\nkl_nested ");
	num(g.in.x), num(g.in.y), num(g.z), num(g.tag[0]), num(g.tag[2]);
	put("\nkl_late16 ");
	num(kl_late16(1, 2, 3, 4, 5, (struct S16){ 6, 7 }, 8));
	struct S24 h = kl_sret_late(1, 2, 3, 4, (struct S16){ 5, 6 }, 200);
	put("\nkl_sret_late ");
	num(h.a), num(h.b), num(h.c);
	kl_void();
	put("\n");
	return out;
}
