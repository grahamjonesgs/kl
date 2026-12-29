/* A null pointer in C, called deep in the task's stack. */
long read_before(long n)
{
	return *(volatile long *)(n - 1);
}
