/* Calls the Kl library until it panics (tests/run/c_library_panic). */
#include <stdio.h>
#include "kl.h"

int main(void)
{
	printf("%ld\n", (long)checked_div(14, 2));
	printf("about to divide by zero\n");
	printf("%ld\n", (long)checked_div(1, 0));
	printf("not reached\n");
	return 0;
}
