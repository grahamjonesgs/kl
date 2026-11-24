/* C's side of tests/run/ffi_repr: the same structs as main.kl, packed and
 * aligned the C way (__attribute__((packed)), _Alignas). C gives its
 * sizeof, _Alignof and offsetof for Kl to compare with size_of, align_of
 * and offset_of, reads the fields of Kl's values through C's types, and
 * fills one of Kl's packed structs. */
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

struct __attribute__((packed)) Hdr {
	uint8_t kind;
	uint32_t len;
	uint16_t flags;
	bool ok;
};
struct Inner { uint16_t a; uint32_t b; };
struct __attribute__((packed)) Outer {
	uint8_t tag;
	struct Inner inner;
	uint32_t arr[3];
};
struct Line { _Alignas(32) uint64_t x; };
struct Holder { uint8_t c; struct Line line; uint8_t d; };
struct Desc { _Alignas(16) uint32_t addr; uint16_t len; uint8_t flags; };
struct Pair { uint8_t x; struct Hdr h; uint16_t y; };

#define L(T, f) offsetof(struct T, f)
static const uint64_t table[][6] = {
	{ sizeof(struct Hdr), _Alignof(struct Hdr), L(Hdr, kind), L(Hdr, len), L(Hdr, flags), L(Hdr, ok) },
	{ sizeof(struct Outer), _Alignof(struct Outer), L(Outer, tag), L(Outer, inner), L(Outer, arr), 0 },
	{ sizeof(struct Line), _Alignof(struct Line), L(Line, x), 0, 0, 0 },
	{ sizeof(struct Holder), _Alignof(struct Holder), L(Holder, c), L(Holder, line), L(Holder, d), 0 },
	{ sizeof(struct Desc), _Alignof(struct Desc), L(Desc, addr), L(Desc, len), L(Desc, flags), 0 },
	{ sizeof(struct Pair), _Alignof(struct Pair), L(Pair, x), L(Pair, h), L(Pair, y), 0 },
};

/* Size (what 0), alignment (1), or the offset of field what - 2. */
uint64_t c_layout(int64_t which, int64_t what)
{
	return table[which][what];
}

/* Kl's values, read through C's types. */
uint64_t c_read_hdr(const struct Hdr *h)
{
	return h->kind + h->len + h->flags + h->ok;
}

uint64_t c_read_outer(const struct Outer *o)
{
	return o->tag + o->inner.a + o->inner.b + o->arr[0] + o->arr[1] + o->arr[2];
}

uint64_t c_read_holder(const struct Holder *h)
{
	return h->c + h->line.x + h->d + ((uintptr_t)&h->line % 32 == 0 ? 1000 : 0);
}

void c_fill_hdr(struct Hdr *h)
{
	h->kind = 9;
	h->len = 0xa1b2c3d4;
	h->flags = 0x5566;
	h->ok = true;
}

void c_fill_pair(struct Pair *p)
{
	p->x = 1;
	p->h.len = 77;
	p->y = 0x1234;
}
