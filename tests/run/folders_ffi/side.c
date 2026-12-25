#include <stdint.h>

int64_t geo_count;

struct __attribute__((packed)) pt { uint8_t tag; int64_t x; };

int64_t from_c(const struct pt *p);

int64_t scale(int64_t n)
{
	geo_count++;
	return 3 * n;
}

int64_t via_c(const struct pt *p)
{
	return from_c(p) + 1;
}
