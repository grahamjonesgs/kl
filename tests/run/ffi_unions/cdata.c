/* C's side of tests/run/ffi_unions: the same unions and bitfield structs
 * as main.kl. C gives sizeof, _Alignof and offsetof, fills values for Kl
 * to read, checks the values Kl made, and takes and returns them by value
 * (each target's C calling convention: x86_64 classifies a union by its
 * fields, f64s alone in SSE registers). */
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

struct Two { double x; };
union Num { int64_t i; double f; uint8_t b[8]; };
union Dbl { double d; struct Two pair; };
union Small { uint8_t a; uint16_t h; uint8_t c[3]; };
union Big { uint64_t words[5]; double d; };
struct Flags {
	bool ready : 1;
	uint8_t mode : 3;
	int8_t level : 4;
	uint32_t count : 20;
	uint32_t : 0;
	uint64_t wide : 40;
	uint16_t tail;
};
struct Cross {
	uint8_t a : 6;
	uint8_t b : 4;
	uint32_t c : 30;
	uint32_t d : 4;
	int16_t e : 9;
	uint8_t : 3;
	int64_t f : 33;
};
/* A C struct with an anonymous union (Kl names it `body`). */
struct Packet {
	uint8_t kind;
	union { int32_t n; double d; uint8_t bytes[8]; } body;
	struct Flags flags;
};
union UBits { uint32_t raw; uint32_t low : 4; int32_t sign : 12; };
struct Tiny { uint8_t a : 2; int8_t b : 3; bool c : 1; };

#define L(T, f) offsetof(T, f)
static const uint64_t table[][5] = {
	{ sizeof(union Num), _Alignof(union Num), L(union Num, i), L(union Num, f), L(union Num, b) },
	{ sizeof(union Dbl), _Alignof(union Dbl), L(union Dbl, d), L(union Dbl, pair), 0 },
	{ sizeof(union Small), _Alignof(union Small), L(union Small, a), L(union Small, h), L(union Small, c) },
	{ sizeof(union Big), _Alignof(union Big), L(union Big, words), L(union Big, d), 0 },
	{ sizeof(struct Flags), _Alignof(struct Flags), L(struct Flags, tail), 0, 0 },
	{ sizeof(struct Cross), _Alignof(struct Cross), 0, 0, 0 },
	{ sizeof(struct Packet), _Alignof(struct Packet), L(struct Packet, kind), L(struct Packet, body), L(struct Packet, flags) },
	{ sizeof(union UBits), _Alignof(union UBits), L(union UBits, raw), 0, 0 },
	{ sizeof(struct Tiny), _Alignof(struct Tiny), 0, 0, 0 },
};

uint64_t c_layout(int64_t which, int64_t what) { return table[which][what]; }

void c_fill_flags(struct Flags *f) {
	memset(f, 0, sizeof *f);
	f->ready = 1;
	f->mode = 6;
	f->level = -7;
	f->count = 999999;
	f->wide = 0xABCDEF0123ull;
	f->tail = 65535;
}

void c_fill_cross(struct Cross *c) {
	c->a = 63;
	c->b = 9;
	c->c = 0x3FFFFFFE;
	c->d = 5;
	c->e = -256;
	c->f = -4294967296ll;
}

void c_fill_packet(struct Packet *p, int which) {
	memset(p, 0, sizeof *p);
	p->kind = (uint8_t)which;
	if (which == 1) p->body.n = -12345;
	else p->body.d = 2.5;
	c_fill_flags(&p->flags);
}

/* Kl's values, checked field by field: the number of fields that differ. */
int64_t c_check_flags(const struct Flags *f, int64_t level, uint64_t wide) {
	return (f->ready != 1) + (f->mode != 3) + (f->level != level) + (f->count != 0xFFFFF) + (f->wide != wide) + (f->tail != 300);
}

int64_t c_check_cross(const struct Cross *c) {
	return (c->a != 1) + (c->b != 15) + (c->c != 123456789) + (c->d != 15) + (c->e != -255) + (c->f != 4294967295ll);
}

int64_t c_check_ubits(union UBits u) { return u.raw; }

double c_num_f(const union Num *n) { return n->f; }

/* By value, both ways. */
union Num c_num_neg(union Num n) { n.f = -n.f; return n; }
union Dbl c_dbl_add(union Dbl a, double x, union Dbl b) { a.d += x + b.pair.x; return a; }
union Small c_small_swap(union Small s) { uint8_t t = s.c[0]; s.c[0] = s.c[2]; s.c[2] = t; return s; }
union Big c_big_sum(union Big b) { union Big r; memset(&r, 0, sizeof r); for (int i = 0; i < 5; i++) r.words[0] += b.words[i]; return r; }
struct Flags c_flags_next(struct Flags f) { f.mode++; f.level = -f.level; f.count += 1; f.wide <<= 1; f.tail -= 1; return f; }
struct Cross c_cross_flip(struct Cross c) { c.e = -c.e; c.f = -c.f; c.a ^= 1; return c; }
struct Tiny c_tiny(struct Tiny t, int64_t k) { t.a = (uint8_t)k; t.b = (int8_t)-k; t.c = !t.c; return t; }
/* Many arguments: the registers run out (x86_64: six integer ones). */
int64_t c_many(union Num a, union Num b, union Small c, struct Tiny d, union Num e, union Small f, struct Tiny g) {
	return a.i + b.i + c.h + d.a + d.b + e.i + f.h + g.b;
}

/* C calling Kl's exports by value. */
union Num kl_num_twice(union Num n);
struct Flags kl_flags_bump(struct Flags f);
int64_t c_call_kl(void) {
	union Num n;
	n.f = 1.25;
	union Num m = kl_num_twice(n);
	struct Flags f;
	c_fill_flags(&f);
	struct Flags g = kl_flags_bump(f);
	return (m.f == 2.5) + 10 * (g.mode == 7) + 100 * (g.level == -6) + 1000 * (g.count == 1000000) + 10000 * (g.ready == 0);
}
