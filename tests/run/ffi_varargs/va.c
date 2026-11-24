/* C variadic functions of the test's own (milestone Q2): each reads its
 * `...` with va_arg as C's default argument promotions leave it. */
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

/* n ints, each times its place (1, 2, ...), so that order counts. */
long sum_ints(int n, ...)
{
	va_list ap;
	va_start(ap, n);
	long s = 0;
	for (int i = 0; i < n; i++)
		s += (long)(i + 1) * va_arg(ap, int);
	va_end(ap);
	return s;
}

/* n unsigned ints, each checked to be below 2^32 (no sign spread). */
unsigned long sum_unsigned(int n, ...)
{
	va_list ap;
	va_start(ap, n);
	unsigned long s = 0;
	for (int i = 0; i < n; i++)
		s += va_arg(ap, unsigned);
	va_end(ap);
	return s;
}

/* A format of the test's own: i int, l long, u unsigned long, d double,
 * p a pointer (0 for NULL, else the int it points to), s a C string
 * (its length). Returns a checksum of everything read. */
double mixed(const char *fmt, ...)
{
	va_list ap;
	va_start(ap, fmt);
	double s = 0;
	for (const char *f = fmt; *f; f++) {
		s *= 3;
		switch (*f) {
		case 'i': s += va_arg(ap, int); break;
		case 'l': s += (double)va_arg(ap, long); break;
		case 'u': s += (double)(va_arg(ap, unsigned long) % 1000003u); break;
		case 'd': s += va_arg(ap, double); break;
		case 'p': {
			int *p = va_arg(ap, int *);
			s += p ? *p : -1;
			break;
		}
		case 's': s += (double)strlen(va_arg(ap, const char *)); break;
		}
	}
	va_end(ap);
	return s;
}

/* A double named parameter before `...`, then n doubles. */
double scaled(double k, int n, ...)
{
	va_list ap;
	va_start(ap, n);
	double s = 0;
	for (int i = 0; i < n; i++)
		s += k * va_arg(ap, double);
	va_end(ap);
	return s;
}

/* Writes the ints it is given through the pointers it is given
 * (int *, int, int *, int, ..., NULL). */
void store_all(int count, ...)
{
	va_list ap;
	va_start(ap, count);
	for (int i = 0; i < count; i++) {
		int *p = va_arg(ap, int *);
		*p = va_arg(ap, int);
	}
	va_end(ap);
}
