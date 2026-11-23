#include <unistd.h>

/* Declared `-> !` in Kl, but it returns. */
void cret(void)
{
	write(2, "C returned\n", 11);
}
