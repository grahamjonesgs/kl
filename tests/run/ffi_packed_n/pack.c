/* C's side of tests/run/ffi_packed_n: the same structs as main.kl, laid
 * out with #pragma pack(N) (each field aligned to at most N, the struct
 * too). C gives its sizeof, _Alignof and offsetof for Kl to compare with
 * size_of, align_of and offset_of, reads Kl's values through C's types,
 * and fills one. */
#include <stddef.h>
#include <stdint.h>

#pragma pack(push, 2)
struct P2 { uint8_t a; uint32_t b; uint64_t c; uint8_t d; };
#pragma pack(pop)
#pragma pack(push, 4)
struct P4 { uint8_t a; uint16_t b; uint64_t c; uint8_t d[3]; };
#pragma pack(pop)
#pragma pack(push, 8)
struct P8 { uint8_t a; uint64_t b; uint16_t c; };
#pragma pack(pop)
#pragma pack(push, 16)
struct P16 { uint8_t a; uint32_t b; };
#pragma pack(pop)
struct Inner { uint16_t x; uint64_t y; };
#pragma pack(push, 4)
struct Nest { uint8_t t; struct Inner inner; struct P2 p; };
#pragma pack(pop)
struct Holds { uint8_t z; struct P2 p; uint32_t w; };

#define L(T, f) offsetof(struct T, f)
static const uint64_t table[][6] = {
	{ sizeof(struct P2), _Alignof(struct P2), L(P2, a), L(P2, b), L(P2, c), L(P2, d) },
	{ sizeof(struct P4), _Alignof(struct P4), L(P4, a), L(P4, b), L(P4, c), L(P4, d) },
	{ sizeof(struct P8), _Alignof(struct P8), L(P8, a), L(P8, b), L(P8, c), 0 },
	{ sizeof(struct P16), _Alignof(struct P16), L(P16, a), L(P16, b), 0, 0 },
	{ sizeof(struct Nest), _Alignof(struct Nest), L(Nest, t), L(Nest, inner), L(Nest, p), 0 },
	{ sizeof(struct Holds), _Alignof(struct Holds), L(Holds, z), L(Holds, p), L(Holds, w), 0 },
};

/* Size (what 0), alignment (1), or the offset of field what - 2. */
uint64_t c_layout(int64_t which, int64_t what)
{
	return table[which][what];
}

uint64_t c_read_p2(const struct P2 *p)
{
	return p->a + p->b + p->c + p->d;
}

uint64_t c_read_p4(const struct P4 *p)
{
	return p->a + p->b + p->c + p->d[0] + p->d[1] + p->d[2];
}

uint64_t c_read_nest(const struct Nest *n)
{
	return n->t + n->inner.x + n->inner.y + n->p.a + n->p.b + n->p.c + n->p.d;
}

void c_fill_holds(struct Holds *h)
{
	h->z = 1;
	h->p.a = 2;
	h->p.b = 3000000000u;
	h->p.c = 400000000000u;
	h->p.d = 5;
	h->w = 6;
}
