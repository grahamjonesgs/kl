/* A C library with threads of its own (RT0): the kernel may run a signal handler on any thread
 * that doesn't block the signal, so on these whenever the program's own thread blocks SIGALRM. */
#include <pthread.h>
#include <stdint.h>
#include <time.h>

static pthread_t own;

static void nap(long ns)
{
	struct timespec t = { 0, ns };
	nanosleep(&t, NULL);
}

static void *idle(void *p)
{
	for (;;)
		nap(50000000);
	return p;
}

void threads_start(int64_t n)
{
	own = pthread_self();
	while (n-- > 0) {
		pthread_t t;
		if (pthread_create(&t, NULL, idle, NULL) == 0)
			pthread_detach(t);
	}
}

/* Is this the thread that called threads_start? */
int64_t threads_own(void)
{
	return pthread_equal(pthread_self(), own) != 0;
}

/* Time passes, with no system call that a signal interrupts. */
void threads_spin(int64_t ms)
{
	struct timespec a, b;
	clock_gettime(CLOCK_MONOTONIC, &a);
	do
		clock_gettime(CLOCK_MONOTONIC, &b);
	while ((b.tv_sec - a.tv_sec) * 1000 + (b.tv_nsec - a.tv_nsec) / 1000000 < ms);
}
