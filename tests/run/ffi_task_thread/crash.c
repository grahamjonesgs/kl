#include <pthread.h>
#include <stdint.h>
#include <unistd.h>

static void *wild(void *a)
{
	*(volatile int64_t *)(intptr_t)4096 = 1;
	return a;
}

/* Another thread writes where there is no memory, while the caller's task runs. */
void crash_in_a_thread(void)
{
	pthread_t t;
	pthread_create(&t, 0, wild, 0);
	sleep(10);
}
