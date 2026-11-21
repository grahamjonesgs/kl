// A fake /dev/klausscpu-mmio for testing the runtime's Linux backend on
// the PC (tests/suite.rs, "the Linux runtime against a fake driver"):
// LD_PRELOADed into an x86_64 program built with `--mmio linux`, it answers
// open, ioctl (KLMMIO_READ, KLMMIO_WAIT as the driver does them),
// clock_gettime and nanosleep, on a fake clock that only sleeps and waits
// advance, so every run is the same.
//   SHIM_MODE       normal | enotty | eperm | eintr | early | einval:
//                   KLMMIO_WAIT works, fails so, gives EINTR after 3 ms,
//                   or times out up to 5 ms early (1 ms passing)
//   SHIM_CHANGE_MS  the fake time (ms) at which SWITCHES reads 1 (else 0)
//   SHIM_TRACE      print each KLMMIO_WAIT call
// At exit it prints the calls it saw and the fake time.
// (Written by the K6-era review of `wait change`.)
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <time.h>
#include <unistd.h>

struct klmmio_access { uint64_t addr, value; };
struct klmmio_wait { uint64_t addr, mask, old; uint32_t timeout_ms, flags; uint64_t value; };
#define KLMMIO_READ _IOWR(0xC1, 0, struct klmmio_access)
#define KLMMIO_WAIT _IOWR(0xC1, 3, struct klmmio_wait)

static int fake_fd = -1;
static uint64_t fake_ns = 1000000000ull;
static int nwait, nread, nsleep;
static uint64_t change_ms = UINT64_MAX;
static const char *mode = "normal";

__attribute__((constructor)) static void init(void)
{
	const char *m = getenv("SHIM_MODE");
	if (m) mode = m;
	const char *c = getenv("SHIM_CHANGE_MS");
	if (c) change_ms = strtoull(c, 0, 0);
}
__attribute__((destructor)) static void fini(void)
{
	fprintf(stderr, "shim: waits=%d reads=%d sleeps=%d fake_ms=%llu\n", nwait, nread, nsleep,
		(unsigned long long)((fake_ns - 1000000000ull) / 1000000));
}

static uint64_t sw(void) { return (fake_ns - 1000000000ull) / 1000000 >= change_ms ? 1 : 0; }

int open(const char *p, int fl, ...)
{
	static int (*real)(const char *, int, ...);
	if (!real) real = dlsym(RTLD_NEXT, "open");
	if (strcmp(p, "/dev/klausscpu-mmio") == 0) {
		fake_fd = real("/dev/null", O_RDWR);
		return fake_fd;
	}
	va_list ap; va_start(ap, fl); int mo = va_arg(ap, int); va_end(ap);
	return real(p, fl, mo);
}

int clock_gettime(clockid_t id, struct timespec *ts)
{
	(void)id;
	ts->tv_sec = fake_ns / 1000000000ull;
	ts->tv_nsec = fake_ns % 1000000000ull;
	return 0;
}

int nanosleep(const struct timespec *a, struct timespec *b)
{
	(void)b;
	nsleep++;
	fake_ns += a->tv_sec * 1000000000ull + a->tv_nsec;
	return 0;
}

int ioctl(int fd, unsigned long req, ...)
{
	va_list ap; va_start(ap, req); void *arg = va_arg(ap, void *); va_end(ap);
	if (fd != fake_fd) { errno = ENOTTY; return -1; }
	if (req == KLMMIO_READ) {
		struct klmmio_access *a = arg; nread++;
		a->value = a->addr == 0xf0040008 ? sw() : 0;
		return 0;
	}
	if (req == KLMMIO_WAIT) {
		struct klmmio_wait *w = arg; nwait++;
		if (getenv("SHIM_TRACE"))
			fprintf(stderr, "shim: WAIT mask %llx old %llx timeout %u flags %u at %llu ms\n",
				(unsigned long long)w->mask, (unsigned long long)w->old, w->timeout_ms, w->flags,
				(unsigned long long)((fake_ns - 1000000000ull) / 1000000));
		if (!strcmp(mode, "enotty")) { errno = ENOTTY; return -1; }
		if (!strcmp(mode, "eperm")) { errno = EPERM; return -1; }
		if (!strcmp(mode, "einval")) { errno = EINVAL; return -1; }
		if (w->timeout_ms > 3600000 || w->flags) { errno = EINVAL; return -1; }
		uint64_t end = fake_ns + (uint64_t)w->timeout_ms * 1000000ull;
		for (;;) {
			w->value = sw();
			if ((w->value ^ w->old) & w->mask) return 0;
			if (fake_ns >= end) { errno = ETIMEDOUT; return -1; }
			if (!strcmp(mode, "eintr")) { fake_ns += 3000000; errno = EINTR; return -1; }
			if (!strcmp(mode, "early") && end - fake_ns <= 5000000) { fake_ns += 1000000; errno = ETIMEDOUT; return -1; } /* a jiffy early; time still passes */
			uint64_t step = end - fake_ns < 10000000 ? end - fake_ns : 10000000;
			fake_ns += step;
		}
	}
	errno = ENOTTY;
	return -1;
}
