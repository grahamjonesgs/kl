/* A C variadic function reading `int`s with va_arg. */
#include <stdarg.h>

int sum_ints(int n, ...)
{
	va_list ap;
	int s = 0;
	va_start(ap, n);
	for (int i = 0; i < n; i++)
		s = s * 10 + va_arg(ap, int);
	va_end(ap);
	return s;
}
