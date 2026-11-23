/* C's side of tests/run/ffi_layout: the same structs, declared in C. Kl
 * gives C pointers into its own values; C measures Kl's sizes and
 * offsets there and compares them with sizeof and offsetof, then reads
 * and writes fields through C's types. */
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

enum level { LOW, MID, HIGH }; /* Kl: enum Level: u8 */

struct Mixed {
	uint8_t a;   /* 0 */
	int64_t b;   /* 8 */
	int16_t c;   /* 16 */
	bool d;      /* 18 */
	uint32_t e;  /* 20 */
	uint8_t f;   /* 24, then 7 of padding */
};
struct Point { int32_t x, y; };
struct Shape {
	struct Point corners[3]; /* 0 */
	uint8_t level;           /* 24: a u8 enum */
	const char *name;        /* 32 */
	uint16_t tags[3];        /* 40 */
	struct Point *next;      /* 48 */
};
struct Tiny { bool on; uint8_t v; };

_Static_assert(sizeof(struct Mixed) == 32, "Mixed");
_Static_assert(offsetof(struct Mixed, f) == 24, "Mixed.f");
_Static_assert(sizeof(struct Shape) == 56, "Shape");
_Static_assert(sizeof(struct Tiny) == 2, "Tiny");

static char out[512];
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
}

/* Kl's offset of a field (`f`, a pointer into Kl's value at `base`)
 * against C's. */
static void check(const char *what, const void *base, const void *f, size_t c_off)
{
	size_t kl = (size_t)((const char *)f - (const char *)base);
	if (kl != c_off) {
		put(what);
		put(": Kl ");
		num((int64_t)kl);
		put(", C ");
		num((int64_t)c_off);
		put("\n");
	}
}

/* Two elements of a Kl array: the distance is Kl's size. */
const char *check_mixed(const struct Mixed *v, const void *a, const void *b, const void *c, const void *d, const void *e,
			const void *f)
{
	at = 0;
	check("sizeof Mixed", &v[0], &v[1], sizeof(struct Mixed));
	check("Mixed.a", v, a, offsetof(struct Mixed, a));
	check("Mixed.b", v, b, offsetof(struct Mixed, b));
	check("Mixed.c", v, c, offsetof(struct Mixed, c));
	check("Mixed.d", v, d, offsetof(struct Mixed, d));
	check("Mixed.e", v, e, offsetof(struct Mixed, e));
	check("Mixed.f", v, f, offsetof(struct Mixed, f));
	/* The values Kl stored, read through C's struct. */
	put("Mixed ");
	num(v->a), put(" "), num(v->b), put(" "), num(v->c), put(" "), num(v->d), put(" "), num(v->e), put(" "), num(v->f);
	put("\n");
	out[at] = 0;
	return out;
}

const char *check_shape(const struct Shape *v, const void *corners, const void *level, const void *name, const void *tags,
			const void *next)
{
	at = 0;
	check("sizeof Shape", &v[0], &v[1], sizeof(struct Shape));
	check("Shape.corners", v, corners, offsetof(struct Shape, corners));
	check("Shape.level", v, level, offsetof(struct Shape, level));
	check("Shape.name", v, name, offsetof(struct Shape, name));
	check("Shape.tags", v, tags, offsetof(struct Shape, tags));
	check("Shape.next", v, next, offsetof(struct Shape, next));
	put("Shape ");
	num(v->corners[2].y), put(" "), num(v->level == HIGH), put(" "), put(v->name), put(" "), num(v->tags[2]), put(" ");
	num(v->next->x);
	put("\n");
	out[at] = 0;
	return out;
}

const char *check_tiny(const struct Tiny *v)
{
	at = 0;
	check("sizeof Tiny", &v[0], &v[1], sizeof(struct Tiny));
	put("Tiny ");
	num(v[0].on), put(" "), num(v[1].on), put(" "), num(v[1].v);
	put("\n");
	out[at] = 0;
	return out;
}

/* C writes a Mixed for Kl to read. */
void fill_mixed(struct Mixed *m)
{
	m->a = 200;
	m->b = -1234567890123LL;
	m->c = -300;
	m->d = true;
	m->e = 4000000000u;
	m->f = 9;
}

void fill_shape(struct Shape *s)
{
	s->corners[1].x = -5;
	s->level = MID;
	s->tags[0] = 65535;
}
