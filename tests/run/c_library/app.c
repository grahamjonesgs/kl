/* The C program the Kl library is linked into (tests/run/c_library). */
#include <stddef.h>
#include <stdio.h>
#include "kl.h"

/* The header's structs have Kl's layout. */
_Static_assert(sizeof(struct shapes_Rec) == 5, "packed");
_Static_assert(offsetof(struct shapes_Rec, value) == 1, "packed");
_Static_assert(sizeof(struct shapes_Grid) == 14, "grid");
_Static_assert(offsetof(struct shapes_Grid, kind) == 12, "grid");
_Static_assert(sizeof(union shapes_Value) == 8, "union");
_Static_assert(sizeof(struct shapes_Mode) == 2, "bitfields");

int main(void)
{
	add(5);
	printf("add 5 %ld\n", (long)add(7));
	struct Pair p = swap_pair((struct Pair){1, 2});
	printf("swapped %ld %ld\n", (long)p.a, (long)p.b);
	fill(&p, 7);
	printf("filled %ld %ld\n", (long)p.a, (long)p.b);
	printf("C: before\n");
	uint64_t n = greet("C", true);
	printf("C: after %lu\n", (unsigned long)n);
	double xs[4] = {1, 2, 3, 4};
	printf("mean %.1f\n", mean(xs, 4));
	struct shapes_Square sq = {6};
	printf("square %ld shape %u\n", (long)square_area(sq), kind_of(3));
	struct shapes_Rec rec = {2, 40};
	struct shapes_Grid g = {{{1, 2, 3}, {4, 5, 6}}, 1};
	int16_t row[3] = {100, 200, 300};
	printf("rec %u grid %ld\n", rec_value(&rec), (long)grid_sum(&g, &row));
	union shapes_Value v = {.d = 1.25};
	struct shapes_Mode m = {.on = 1, .speed = 14, .trim = 100};
	union shapes_Value w = value_twice(v, &m);
	printf("value %.2f mode %d %d %d\n", w.d, m.on, m.speed, m.trim);
	printf("args %ld\n", (long)arg_count());
	printf("finished %ld\n", (long)finish());
	return 0;
}
