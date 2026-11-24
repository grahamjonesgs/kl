/* C globals Kl declares with `extern let` and `extern var` (milestone Q2). */
#include <stdbool.h>
#include <stdint.h>

struct point {
	int32_t x, y;
};

int counter;                       /* zero, in .bss */
const char *greeting = "hello";    /* a pointer, in .data */
double scale = 1.5;
int64_t table[4] = {10, 20, 30, 40};
struct point origin = {3, -4};
bool ready = true;
uint8_t level = 200;
const int32_t limit = 7;           /* read-only: `extern let` */
struct point path[2] = {{1, 2}, {5, 6}};

/* C's side: what Kl wrote is there, and C's writes Kl sees. */
int64_t c_bump(void)
{
	counter += 1;
	scale *= 2;
	origin.x += 100;
	table[3] = -1;
	return counter + table[0] + (ready ? 1000 : 0) + level;
}

const char *c_greeting(void)
{
	return greeting;
}
