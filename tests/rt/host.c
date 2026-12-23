/*
 * klrt.c's meeting with the host system, piece by piece (SELF_HOSTING_PLAN §152): errno, the
 * clock, sleeping, the executable's path, `every` handlers' timer, and on macOS the errno and
 * signal tables, prctl and the thread numbers. It includes klrt.c, to reach its static functions.
 *
 * tests/suite.rs `runtime_host` runs it on the PC. On the Mac, from the repository:
 *   mkdir -p DIR && clang -Wall -Wextra -O1 -DKL_MMIO_MOCK -DKL_PROCESS tests/rt/host.c -o DIR/host && DIR/host DIR
 * It writes only in DIR. Exit 0 and "host ok", or a line for each failed check and exit 1.
 * Times have strict lower bounds only (a busy machine is late).
 */
#include "../../runtime/klrt.c"
#include <sys/resource.h>

static int bad;
#define CK(x) do { if (!(x)) { bad++; fprintf(stderr, "host.c:%d: %s\n", __LINE__, #x); } } while (0)

static const char *dir;
static char path_buf[2][4096];
static const char *in_dir(int k, const char *name)
{
	snprintf(path_buf[k], sizeof path_buf[k], "%s/%s", dir, name);
	return path_buf[k];
}

static int same(const char *a, const char *b)
{
	return strcmp(a, b) == 0;
}

/* The numbers Kl sees, which are Linux's, from real failures. */
static void errors(void)
{
	char b[8], name[600];
	errno = EAGAIN;
	CK(kl_os_errno() == 11);
	CK(errno == EAGAIN);
	errno = ENOENT;
	CK(kl_os_errno() == 2);
	memset(name, 'a', sizeof name - 1);
	name[sizeof name - 1] = 0;
	CK(kl_os_open(name, 0) == -36); /* ENAMETOOLONG */
	const char *a = in_dir(0, "loopa"), *l = in_dir(1, "loopb");
	unlink(a);
	unlink(l);
	CK(symlink("loopb", a) == 0 && symlink("loopa", l) == 0);
	CK(kl_os_open(a, 0) == -40); /* ELOOP */
	unlink(a);
	unlink(l);
	const char *d = in_dir(0, "d"), *f = in_dir(1, "d/f");
	unlink(f);
	rmdir(d);
	CK(mkdir(d, 0700) == 0);
	int64_t fd = kl_os_open(f, 1);
	CK(fd > 2 && (fcntl((int)fd, F_GETFD) & FD_CLOEXEC));
	CK(kl_os_rmdir(d) == -39); /* ENOTEMPTY */
	close((int)fd);
	unlink(f);
	CK(kl_os_rmdir(d) == 0);
	CK(kl_os_rmdir(d) == -2);
	int p[2];
	CK(pipe_high(p) == 0 && p[0] > 2 && p[1] > 2);
	CK((fcntl(p[0], F_GETFD) & FD_CLOEXEC) && (fcntl(p[1], F_GETFD) & FD_CLOEXEC));
	CK(kl_os_nonblock(p[0], 1) == 0);
	CK(read(p[0], b, 1) == -1 && kl_os_errno() == 11);
	CK(kl_cpu_syscall(63, p[0], (int64_t)(intptr_t)b, 1, 0, 0, 0) == -11);
	CK(kl_cpu_syscall(64, p[1], (int64_t)(intptr_t)"x", 1, 0, 0, 0) == 1);
	CK(kl_cpu_syscall(999, 0, 0, 0, 0, 0, 0) == -38); /* ENOSYS */
	CK(kl_cpu_syscall(172, 0, 0, 0, 0, 0, 0) == getpid());
	CK(kl_cpu_syscall(178, 0, 0, 0, 0, 0, 0) == getpid()); /* the main thread's */
	close(p[0]);
	close(p[1]);
	CK(same(kl_os_strerror(2), "No such file or directory"));
	CK(same(kl_os_strerror(39), "Directory not empty"));
	CK(same(kl_os_strerror(41), "unknown error")); /* no error has this number */
	CK(same(kl_os_strerror(0), "unknown error"));
	CK(same(kl_os_strerror(4000), "unknown error"));
}

/* A child ended by each signal, sent by Linux's number and waited for. The child is this program
 * (`idle`), whose signals all have their default: a coreutils `sleep` written in Rust ignores 13
 * and catches 7 and 11 once it has started. */
static void signals(char *argv0)
{
	char args[4200];
	int n = snprintf(args, sizeof args, "%s%cidle%c", dir, 0, 0);
	static const int nums[] = { 1, 2, 3, 6, 7, 9, 10, 11, 12, 13, 14, 15, 31 };
	int64_t none[2];
	for (size_t i = 0; i < sizeof nums / sizeof nums[0]; i++) {
		int64_t pid = kl_os_spawn(argv0, args, n, 0, none);
		CK(pid > 0);
		if (pid <= 0)
			return;
		CK(kl_os_try_wait(pid) == 1000000);
		CK(kl_os_kill(pid, nums[i]) == 0);
		int64_t w = kl_os_wait(pid);
		CK((w & ~(int64_t)128) == 256 + nums[i]);
		if ((w & ~(int64_t)128) != 256 + nums[i])
			fprintf(stderr, "host.c: signal %d gave %lld\n", nums[i], (long long)w);
	}
	CK(kl_os_wait(getpid()) == -10); /* ECHILD */
	CK(kl_os_spawn("no-such-program-kl", "", 0, 0, none) == -2);
}

static void path_of(const char *argv0)
{
	char got[4097], want[PATH_MAX];
	int64_t n = kl_os_exe_path(got, 4096);
	CK(n > 0 && n <= 4096);
	if (n <= 0)
		return;
	got[n] = 0;
	CK(realpath(argv0, want) && same(got, want));
	CK(kl_os_exe_path(got, 5) == 5 && memcmp(got, want, 5) == 0);
}

static void sleeps(void)
{
	uint64_t t0 = kl_os_now_ms();
	int64_t a = mono_ns();
	CK((int64_t)t0 <= a / 1000000 && (int64_t)t0 + 1000 >= a / 1000000); /* the same clock */
	kl_os_sleep_ms(0);
	for (int i = 0; i < 10; i++) {
		a = mono_ns();
		t0 = kl_os_now_ms();
		kl_os_sleep_ms(15);
		CK(mono_ns() - a >= 15000000);
		CK(kl_os_now_ms() - t0 >= 15);
	}
}

static volatile int ticks[3];
static volatile int64_t order_bad;
static void tick0(void) { ticks[0]++; }
static void tick1(void) { ticks[1]++; errno = EIO; /* mustn't reach the program */ }
static void tick2(void) { ticks[2]++; order_bad += ticks[2] != 1; }

/* Three handlers while the program sleeps: no tick too many, none after the stop, and the
 * sleep as long as asked though every tick interrupts it. */
static void timers(void)
{
	static const int64_t ms[] = { 10, 25, 400 };
	static void (*const bodies[])(void) = { tick0, tick1, tick2 };
	static int64_t next[3];
	int64_t a = mono_ns();
	kl_every_start_several(3, ms, bodies, next);
	errno = ENOENT;
	kl_os_sleep_ms(700);
	CK(errno != EIO); /* (nanosleep may leave its own: macOS's leaves ETIMEDOUT when it returns 0) */
	every_stop();
	int64_t el = (mono_ns() - a) / 1000000;
	int n[3] = { ticks[0], ticks[1], ticks[2] };
	CK(el >= 700);
	CK(n[0] >= 5 && n[0] <= el / 10);
	CK(n[1] >= 2 && n[1] <= el / 25);
	CK(n[2] >= 1 && n[2] <= el / 400 && (el >= 800 || !order_bad));
	kl_os_sleep_ms(60);
	CK(n[0] == ticks[0] && n[1] == ticks[1] && n[2] == ticks[2]);
}

#ifdef __APPLE__
/* Every error and signal goes there and back; each named one has Linux's number. */
static void tables(void)
{
	static const struct { int mac, lin; } named[] = {
		{ EPERM, 1 }, { EDOM, 33 }, { ERANGE, 34 }, { EAGAIN, 11 }, { EDEADLK, 35 }, { ENAMETOOLONG, 36 },
		{ ENOSYS, 38 }, { ENOTEMPTY, 39 }, { ELOOP, 40 }, { EOVERFLOW, 75 }, { EILSEQ, 84 }, { ENOTSOCK, 88 },
		{ ENOTSUP, 95 }, { EOPNOTSUPP, 95 }, { EADDRINUSE, 98 }, { ECONNRESET, 104 }, { ETIMEDOUT, 110 },
		{ ECONNREFUSED, 111 }, { EINPROGRESS, 115 }, { ESTALE, 116 }, { EDQUOT, 122 }, { ECANCELED, 125 },
	};
	static char seen[2000];
	for (size_t i = 0; i < sizeof named / sizeof named[0]; i++)
		CK(errno_linux(named[i].mac) == named[i].lin);
	for (int e = 1; e <= ELAST; e++) {
		int l = errno_linux(e);
		CK(l > 0 && l < (int)sizeof seen);
		CK(!same(kl_os_strerror(l), "unknown error"));
		if (e == EOPNOTSUPP)
			continue;
		CK(!seen[l]);
		seen[l] = 1;
		CK(errno_host(l) == e);
	}
	errno = ETIMEDOUT;
	CK(*__errno_location() == 110 && errno == ETIMEDOUT);
	for (int s = 1; s < NSIG; s++)
		CK(sig_host(sig_linux(s)) == s);
	CK(sig_host(0) == 0);
	CK(sig_host(16) == -1 && sig_host(30) == -1 && sig_host(64) == -1);
	CK(kl_os_kill(getpid(), 16) == -22 && kl_os_kill(getpid(), 0) == 0);
}

static void *other_thread(void *p)
{
	*(int64_t *)p = kl_cpu_syscall(178, 0, 0, 0, 0, 0, 0);
	return NULL;
}

/* prctl(PR_SET_PDEATHSIG): "parent" starts "tied" and ends; "tied" must end too. */
static void parents(char *argv0)
{
	int64_t other = 0;
	pthread_t t;
	CK(pthread_create(&t, NULL, other_thread, &other) == 0 && pthread_join(t, NULL) == 0);
	CK(other > 0 && other != getpid());
	CK(prctl(2, 9ul) == -1 && errno == EINVAL);
	CK(prctl(1, 16ul) == -1 && errno == EINVAL);
	const char *f = in_dir(0, "tied.pid");
	unlink(f);
	char args[4200];
	int n = snprintf(args, sizeof args, "%s%cparent%c", dir, 0, 0);
	int64_t none[2], p = kl_os_spawn(argv0, args, n, 0, none);
	CK(p > 0 && kl_os_wait(p) == 0);
	FILE *q = fopen(f, "r");
	int pid = 0, gone = 0;
	CK(q && fscanf(q, "%d", &pid) == 1 && pid > 1);
	if (q)
		fclose(q);
	for (int i = 0; i < 1000 && pid > 1 && !gone; i++) {
		gone = kill(pid, 0) < 0 && errno == ESRCH;
		kl_os_sleep_ms(5);
	}
	CK(gone);
	if (!gone && pid > 1)
		kill(pid, SIGKILL);
	unlink(f);
}

static int tied(void)
{
	if (prctl(1, 9ul) != 0 || prctl(1, 9ul) != 0) /* a second call is harmless */
		return 1;
	const char *f = in_dir(0, "tied.pid"), *part = in_dir(1, "tied.part");
	FILE *q = fopen(part, "w");
	fprintf(q, "%d\n", getpid());
	fclose(q);
	rename(part, f);
	kl_os_sleep_ms(60000);
	return 1;
}

static int parent(char *argv0)
{
	char args[4200];
	int64_t none[2];
	int n = snprintf(args, sizeof args, "%s%ctied%c", dir, 0, 0);
	if (kl_os_spawn(argv0, args, n, 0, none) <= 0)
		return 1;
	const char *f = in_dir(0, "tied.pid");
	for (int i = 0; i < 2000 && access(f, F_OK) != 0; i++)
		kl_os_sleep_ms(5);
	return access(f, F_OK) != 0;
}
#endif

int main(int argc, char **argv)
{
	if (argc < 2) {
		fprintf(stderr, "usage: host DIR\n");
		return 2;
	}
	dir = argv[1];
	if (argc > 2 && same(argv[2], "idle")) {
		kl_os_sleep_ms(60000);
		return 0;
	}
	/* (A shell's background job inherits these two ignored.) */
	signal(SIGINT, SIG_DFL);
	signal(SIGQUIT, SIG_DFL);
	/* No core dumps, nor (Linux: a limit of 1) crash reports, from the children. */
	struct rlimit rl;
	getrlimit(RLIMIT_CORE, &rl);
	rl.rlim_cur = rl.rlim_max < 1 ? rl.rlim_max : 1;
	setrlimit(RLIMIT_CORE, &rl);
#ifdef __APPLE__
	if (argc > 2)
		return same(argv[2], "tied") ? tied() : parent(argv[0]);
	tables();
	parents(argv[0]);
#endif
	errors();
	signals(argv[0]);
	path_of(argv[0]);
	sleeps();
	timers();
	if (!bad)
		printf("host ok\n");
	return bad != 0;
}
