/* Ready some time after later(). */
#include <time.h>

int level, seen;
static struct timespec end;

void later(int ms)
{
	clock_gettime(CLOCK_MONOTONIC, &end);
	end.tv_nsec += ms * 1000000L;
	if (end.tv_nsec >= 1000000000L) {
		end.tv_nsec -= 1000000000L;
		end.tv_sec++;
	}
}

int is_ready(void)
{
	struct timespec t;
	clock_gettime(CLOCK_MONOTONIC, &t);
	seen++;
	return t.tv_sec > end.tv_sec || (t.tv_sec == end.tv_sec && t.tv_nsec >= end.tv_nsec);
}
