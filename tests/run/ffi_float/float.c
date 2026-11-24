/* C's side of tests/run/ffi_float/main.kl (milestone N): f64 is C's
 * double, alone and in structs of every shape, both ways, compiled by the
 * target's clang. */
#include <stddef.h>
#include <stdint.h>

struct D1 { double x; };
struct D2 { double x, y; };
struct DI { double x; int64_t n; };
struct ID { int32_t a; double x; };
struct DS { double x; int32_t k; };
struct D3 { double x, y, z; };
struct Arr { double v[2]; };
struct Mixed { uint8_t tag; double v; uint16_t w; };
struct __attribute__((packed)) Packed { uint8_t tag; double v; };

double twice(double x) { return 2 * x; }
double sum10(double a, double b, double c, double d, double e, double f, double g, double h, double i, double j)
{
	return a + 2 * b + 3 * c + 4 * d + 5 * e + 6 * f + 7 * g + 8 * h + 9 * i + 10 * j;
}
double mixed_args(int64_t a, double b, int32_t c, double d, uint8_t e) { return (double)a + b * 10 + (double)c * 100 + d * 1000 + (double)e * 10000; }
struct D1 d1(struct D1 s) { s.x += 1; return s; }
struct D2 d2(struct D2 s) { double t = s.x; s.x = s.y; s.y = t; return s; }
struct DI di(struct DI s) { s.x *= (double)s.n; s.n += 1; return s; }
struct ID id_(struct ID s) { s.x -= s.a; s.a *= 2; return s; }
struct DS ds(struct DS s) { s.x /= 4; s.k = -s.k; return s; }
struct D3 d3(struct D3 s) { struct D3 r = { s.z, s.x, s.y }; return r; }
struct Arr arr(struct Arr s) { s.v[0] += s.v[1]; return s; }
struct Mixed mixed(struct Mixed s) { s.tag++; s.v = -s.v; s.w = (uint16_t)(s.w * 2); return s; }
double late_d2(double a, double b, double c, double d, double e, double f, double g, double h, struct D2 s, int64_t k)
{
	return a + b + c + d + e + f + g + h + s.x * 100 + s.y * 1000 + (double)k * 10000;
}
double ptr_sum(const double *p, int64_t n)
{
	double t = 0;
	for (int64_t i = 0; i < n; i++)
		t += p[i];
	return t;
}
void scale(double *p, int64_t n, double k)
{
	for (int64_t i = 0; i < n; i++)
		p[i] *= k;
}
double d3_sum(const struct D3 *s) { return s->x + s->y + s->z; }
double packed_get(const struct Packed *p) { return p->v; }
void packed_set(struct Packed *p, double v) { p->v = v; p->tag = 7; }
int64_t c_layout(void)
{
	return (int64_t)(sizeof(struct Mixed) * 1000000 + offsetof(struct Mixed, v) * 10000 + offsetof(struct Mixed, w) * 100 + sizeof(struct Packed));
}

/* C calling Kl. */
double kl_half(double x);
struct D2 kl_d2(struct D2 s);
struct DI kl_di(struct DI s, double k);
struct D3 kl_d3(struct D3 s);
double kl_sum9(double a, double b, double c, double d, double e, double f, double g, double h, double i);
struct ID kl_id(int64_t a, struct ID s);

double call_kl(void)
{
	struct D2 p = kl_d2((struct D2){1.5, 2.25});
	struct DI q = kl_di((struct DI){0.5, 3}, 4);
	struct D3 r = kl_d3((struct D3){1, 2, 3});
	struct ID s = kl_id(10, (struct ID){5, 0.25});
	return kl_half(3) + p.x * 10 + p.y * 100 + q.x * 1000 + (double)q.n * 10000 + r.x * 1e5 + r.z * 1e6
		+ kl_sum9(1, 2, 3, 4, 5, 6, 7, 8, 9) * 1e7 + (double)s.a * 1e10 + s.x * 1e11;
}
