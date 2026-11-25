/* A C signal handler changes C globals while Kl waits for them: SIGPROF
   every 5 ms of the process's CPU time (which Kl's polling uses). */
#include <signal.h>
#include <string.h>
#include <sys/time.h>

struct status { int ticks; int done; };

volatile int ticks;
struct status st;

static void tick(int sig)
{
	(void)sig;
	ticks++;
	st.ticks = ticks;
	if (ticks == 5)
		st.done = 1;
}

void start_ticks(void)
{
	struct sigaction sa;
	struct itimerval it = { { 0, 5000 }, { 0, 5000 } };
	memset(&sa, 0, sizeof sa);
	sa.sa_handler = tick;
	sa.sa_flags = SA_RESTART;
	sigaction(SIGPROF, &sa, 0);
	setitimer(ITIMER_PROF, &it, 0);
}

void stop_ticks(void)
{
	struct itimerval it = { { 0, 0 }, { 0, 0 } };
	setitimer(ITIMER_PROF, &it, 0);
	signal(SIGPROF, SIG_IGN);
}
