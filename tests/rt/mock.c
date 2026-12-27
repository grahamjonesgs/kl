/*
 * klrt.c's clock for tests (KL_MOCK_TEST, SELF_HOSTING_PLAN §166), piece by piece: what happens
 * when, in which order, and each way to stop. It includes klrt.c, to reach its static functions.
 * tests/suite.rs `runtime_host` builds and runs it (on a Mac by hand, as host.c says).
 * Exit 0 and "mock ok", or a line for each failed check and exit 1.
 */
#include "../../runtime/klrt.c"
#include <sys/wait.h>

static int bad;
#define CK(x) do { if (!(x)) { bad++; fprintf(stderr, "mock.c:%d: %s\n", __LINE__, #x); } } while (0)

#define LEDS 0xf0040000u
#define SWITCHES 0xf0040008u
static const struct kl_loc here = {"t.kl", 4, 7, 9};
static uint64_t rd(uint64_t a) { return kl_mmio_read(a, "Dev.reg", 7, &here); }
static void wr(uint64_t a, uint64_t v) { kl_mmio_write(a, v, "Dev.reg", 7, &here); }

/* What ran, a letter each. */
static char log_[256];
static int log_n;
static void note(char c) { log_[log_n++] = c; log_[log_n] = 0; }
static int logged(const char *s) { int r = strcmp(log_, s) == 0; if (!r) fprintf(stderr, "log: %s\n", log_); log_n = 0; log_[0] = 0; return r; }

static void (*closure)(int64_t);
static void fire(void *p) { closure((int64_t)(intptr_t)p); }
static void after(int64_t us, int64_t k) { kl_mock_after(us, &(struct kl_event){fire, (void *)(intptr_t)k}); }

static uint64_t at_[8];
static void a(void) { note('A'); at_[0] = mock_cycles; }
static void b(void) { note('B'); at_[1] = mock_cycles; }
static void (*const two[])(void) = {a, b};
static void event(int64_t k) { note((char)('a' + k)); at_[2] = mock_cycles; }

/* At one moment: closures in the order given, then handlers in declaration order; both ends of
 * run_for's time count. */
static void order(void)
{
	int64_t ms[] = {10, 15};
	kl_every_start_several(2, ms, two, NULL);
	closure = event;
	after(30000, 1);
	after(30000, 0);
	after(100, 2);
	kl_mock_run_for(29999);
	CK(logged("cABA"));
	kl_mock_run_for(1);
	CK(logged("baAB"));
	CK(kl_mock_now() == 30000 && at_[0] == 3000000 && at_[1] == 3000000);
	kl_mock_run_for(20000);
	CK(logged("ABA"));
}

/* `critical` holds handlers off, not closures; a run missed by a period is lost. */
static void held(void)
{
	kl_every_start(1, a);
	closure = event;
	after(2500, 0);
	int64_t on = kl_irq_disable();
	CK(on == 1 && kl_irq_disable() == 0);
	kl_cpu_delay(43); /* 3.52 ms */
	CK(at_[2] == 250000);
	kl_irq_restore(0);
	CK(logged("a"));
	kl_irq_restore(on);
	CK(logged("A") && at_[0] == 43 * 8192);
	kl_mock_run_for(1000);
	CK(logged("A") && at_[0] == 400000);
}

/* A closure sets a register while the program waits for it in `critical` and in a handler. */
static void set_leds(int64_t v) { note('s'); kl_mock_set(SWITCHES, 0xffff, (uint64_t)v, "Board.switches", 14); }
static void waits(void) { note('('); while (!rd(SWITCHES)) {} note(')'); }
static void outside(void)
{
	closure = set_leds;
	after(5000, 3);
	int64_t on = kl_irq_disable();
	while (!rd(SWITCHES)) {}
	CK(kl_mock_now() >= 5000 && kl_mock_now() <= 5002);
	kl_irq_restore(on);
	set_leds(0);
	kl_every_start(1, waits);
	after(1500, 1);
	kl_mock_run_for(1200);
	CK(logged("ss(s)"));
	CK(kl_mock_now() >= 6500 && kl_mock_now() < 6510);
}

/* The waits: on handlers, with a limit, on a register, by the os clock and by the CPU. */
static void sleeps(void)
{
	kl_every_start(7, a);
	int64_t on = kl_irq_disable();
	kl_irq_wait(on);
	CK(mock_cycles == 700000 && logged(""));
	kl_irq_restore(on);
	CK(logged("A"));
	int64_t until = kl_irq_deadline(3, 1, 1);
	on = kl_irq_disable();
	CK(kl_irq_wait_until(until) == 1 && kl_irq_wait_until(until) == 0);
	kl_irq_restore(on);
	CK(mock_cycles == 1000000);
	CK(kl_irq_deadline(-3, 1, 1) == 1000000 && kl_irq_deadline(INT64_MAX, 0, 1000) == INT64_MAX);
	uint64_t v;
	CK(kl_mmio_wait(SWITCHES, 0xffff, 0, 2, 1, 1, &v, "Board.switches", 14, &here) == 0);
	CK(mock_cycles == 1200000 && v == 0);
	closure = set_leds;
	after(300, 9);
	CK(kl_mmio_wait(SWITCHES, 0xffff, 0, 0, 0, 0, &v, "Board.switches", 14, &here) == 1 && v == 9);
	CK(kl_mock_now() == 12301);
	log_n = 0;
	kl_os_sleep_ms(10);
	CK(kl_mock_now() == 22301 && kl_os_now_ms() == 22 && rd(0xf00f0040u) == 22 && logged("AA"));
	kl_cpu_wait();
	CK(kl_mock_now() == 28000 && logged("A"));
	/* `wait 10 ms`, and `wait REG within 1 ms`. */
	CK(kl_clock_now() == 28000000);
	kl_wait_time(10, 1, 1);
	CK(kl_mock_now() == 38000 && logged("A"));
	kl_wait_time(-1, 1, 1);
	until = kl_irq_poll_end(1, 1, 1);
	CK(!kl_irq_poll_over(until) && kl_mock_now() == 38000);
	kl_os_sleep_ms(1);
	CK(kl_irq_poll_over(until) && kl_irq_poll_end(INT64_MAX, 0, 1000) == INT64_MAX);
}

/* The timer's registers over a long wait: the count is what is over since the last whole turn. */
static void timer(void)
{
	wr(0xf00f0030u, 999);
	kl_os_sleep_ms(1);
	CK(rd(0xf00f0038u) == 100 && rd(0xf00f0008u) == 1);
}

/* Writes, by register and time; `print` and TX_DATA in what was sent. */
static void records(void)
{
	uint64_t v;
	int64_t t;
	CK(!kl_mock_last(LEDS, &v) && kl_mock_write(LEDS, 0, &v, &t) == -1);
	wr(LEDS, 5);
	wr(SWITCHES, 7);
	wr(LEDS, 6);
	CK(kl_mock_last(LEDS, &v) && v == 6);
	int64_t k = kl_mock_write(LEDS, 0, &v, &t);
	CK(v == 5 && t == 0);
	k = kl_mock_write(LEDS, k, &v, &t);
	CK(v == 6 && t == 2 && kl_mock_write(LEDS, k, &v, &t) == -1);
	kl_mock_set(LEDS, 0xf0, 0xff, "Board.leds", 10);
	CK(rd(LEDS) == 0xf6);
	kl_print_str("ab\n", 3);
	wr(0xf0010000u, 'x'); /* lost: the line feed is on its way */
	kl_mock_run_for(4);
	wr(0xf0010000u, 'y');
	char out[8];
	CK(kl_mock_output_len() == 4 && kl_mock_lost(0) == 1);
	kl_mock_output(out);
	CK(memcmp(out, "ab\ny", 4) == 0 && kl_mock_output_len() == 0);
	CK(!memcmp("ab\ny", out, 4));
}

/* Typed bytes come one each 20 us, and are lost when 16 wait. */
static void typed(void)
{
	kl_mock_type((const uint8_t *)"abcdefghijklmnopqrst", 20);
	CK(rd(0xf0010010u) == 2);
	kl_mock_run_for(20);
	CK(rd(0xf0010010u) == 0 && rd(0xf0010008u) == 'a');
	kl_mock_run_for(400);
	CK(rd(0xf0010010u) == 4 && kl_mock_lost(1) == 3);
	CK(rd(0xf0010008u) == 'b');
	kl_mock_type((const uint8_t *)"z", 1);
	kl_mock_run_for(100);
	for (int k = 0; k < 15; k++)
		CK(rd(0xf0010008u) == (uint64_t)('c' + k));
	CK(rd(0xf0010008u) == 'z' && rd(0xf0010010u) == 2 && kl_mock_lost(1) == 3);
}

static void reads(int64_t k) { (void)k; rd(SWITCHES); rd(0xf0010008u); note('r'); }
/* A closure's reads change nothing. */
static void looks(void)
{
	kl_mock_type((const uint8_t *)"q", 1);
	closure = reads;
	after(50, 0);
	kl_mock_run_for(100);
	CK(logged("r") && kl_mock_now() == 100 && rd(0xf0010008u) == 'q');
}

/* The program and the test take turns: a loop that never returns, paused and gone on with; and
 * one that returns, after which only the clock goes on. */
static void loops(void *p) { (void)p; for (;;) { note('p'); kl_os_sleep_ms(10); wr(LEDS, 1); } }
static void once(void *p) { (void)p; note('<'); kl_os_sleep_ms(3); note('>'); }
static void start(void (*f)(void *)) { kl_mock_start(&(struct kl_event){f, NULL}); }
static void turns(void)
{
	kl_every_start(4, a);
	kl_mock_run_for(4000);
	CK(logged("A"));
	start(loops);
	CK(logged(""));
	kl_mock_run_for(0);
	CK(logged("p"));
	kl_mock_run_for(9999);
	CK(logged("AA"));
	uint64_t v;
	CK(!kl_mock_last(LEDS, &v) && rd(SWITCHES) == 0 && kl_mock_now() == 13999);
	kl_mock_run_for(1);
	CK(!kl_mock_last(LEDS, &v)); /* its sleep is over; the write takes the next 1 us */
	kl_mock_run_for(1);
	CK(kl_mock_last(LEDS, &v) && logged(""));
	kl_mock_run_for(1);
	CK(kl_mock_now() == 14002 && logged("p"));
}
static void returns(void)
{
	kl_every_start(1, a);
	closure = event;
	after(5000, 0);
	start(once);
	kl_mock_run_for(2000);
	CK(logged("<AA"));
	kl_mock_run_for(4000);
	CK(logged("A>a") && kl_mock_now() == 6000);
}

/* Each way to stop: the end of the message, at t.kl:7:9. */
static void c_write(int64_t k) { (void)k; wr(LEDS, 1); }
static void c_wait(int64_t k) { (void)k; kl_os_sleep_ms(1); }
static void c_run(int64_t k) { (void)k; kl_mock_run_for(1); }
static void c_spin(int64_t k) { (void)k; while (!rd(SWITCHES)) {} }
static void in_after(void (*f)(int64_t)) { closure = f; after(1, 0); kl_mock_run_for(10); }
static void s_write(void) { in_after(c_write); }
static void s_wait(void) { in_after(c_wait); }
static void s_run(void) { in_after(c_run); }
static void s_spin(void) { in_after(c_spin); }
static void s_set(void) { kl_mock_set(0xf00f0040u, ~0ull, 1, "Timer.clock_ms", 14); }
static void s_rx(void) { kl_mock_set(0xf0010008u, 0xff, 1, "Uart.rx_data", 12); }
static void s_critical(void) { kl_irq_disable(); kl_mock_run_for(1); }
static void s_never(void) { int64_t on = kl_irq_disable(); kl_irq_wait(on); }
static void s_handler(void) { kl_every_start(1, waits); kl_mock_run_for(2000); }

static void p_spin(void *p) { (void)p; rd(SWITCHES); for (volatile unsigned k = 0;; k++) {} }
static int deep(volatile int *a) { volatile int b[64]; b[0] = *a + 1; return deep(b) + b[0]; }
static void p_deep(void *p) { (void)p; volatile int a = 0; rd(SWITCHES); deep(&a); }
static void p_critical(void *p) { (void)p; kl_irq_disable(); for (;;) rd(SWITCHES); }
static void p_run(void *p) { (void)p; kl_mock_run_for(1); }
static void s_started(void (*f)(void *)) { start(f); kl_mock_run_for(1000); }
static void s_stuck(void) { s_started(p_spin); }
static void s_deep(void) { s_started(p_deep); }
static void s_long(void) { s_started(p_critical); }
static void s_inside(void) { s_started(p_run); }
static void s_twice(void) { start(once); start(once); }
static void s_late_write(void) { start(once); wr(LEDS, 1); }
static void s_late_wait(void) { start(once); kl_os_sleep_ms(1); }
static void s_late_look(void) { s_started(loops); while (!rd(SWITCHES)) {} }

static void stops(void (*f)(void), const char *want)
{
	int p[2];
	CK(pipe(p) == 0);
	fflush(stdout);
	pid_t pid = fork();
	if (pid == 0) {
		dup2(p[1], 2);
		close(p[0]);
		f();
		_exit(0);
	}
	close(p[1]);
	char t[2048];
	size_t n = 0;
	ssize_t r;
	while (n < sizeof t - 1 && (r = read(p[0], t + n, sizeof t - 1 - n)) > 0)
		n += (size_t)r;
	t[n] = 0;
	close(p[0]);
	int st;
	waitpid(pid, &st, 0);
	if (!WIFEXITED(st) || WEXITSTATUS(st) != 101 || strncmp(t, "panic at t.kl:7:9: ", 19) != 0 || !strstr(t, want)) {
		bad++;
		fprintf(stderr, "mock.c: want `%s` and 101, got %d: %s\n", want, st, t);
	}
}

static void stopping(void)
{
	stops(s_write, "can't write `Dev.reg`: it plays the world outside");
	stops(s_wait, "can't sleep: it plays the world outside");
	stops(s_run, "can't call `mock.run_for`");
	stops(s_spin, "has read registers 100,000 times");
	stops(s_set, "`Timer.clock_ms` can't be set: it follows the mock's clock");
	stops(s_rx, "`Uart.rx_data` can't be set: the mock works it out");
	stops(s_critical, "in `critical` or a handler");
	stops(s_never, "this wait would never end");
	stops(s_stuck, "the program has computed for 3 s since it was here");
	stops(s_deep, "the program has used up its stack");
	stops(s_long, "still in `critical` 1 s after");
	stops(s_inside, "the program can't call `mock.run_for`");
	stops(s_twice, "has started its program already");
	stops(s_late_write, "the test can't write `Dev.reg` after `mock.start`");
	stops(s_late_wait, "the test can't sleep after `mock.start`");
	stops(s_late_look, "wait with `mock.run_until`");
	stops(s_handler, "an `every` handler is still running 1 s after");
}

/* KL_MMIO_MOCK's script counts the program's reads; mock.set ends it. */
static void script(void)
{
	setenv("KL_MMIO_MOCK", "0xf0040008=1,0xf0040008@2=2,0xf0040008@4=3,uart=4142", 1);
	mock_init();
	CK(rd(SWITCHES) == 1 && rd(SWITCHES) == 1 && rd(SWITCHES) == 2);
	kl_mock_set(SWITCHES, 0xffff, 8, "Board.switches", 14);
	CK(rd(SWITCHES) == 8 && rd(SWITCHES) == 8 && rd(SWITCHES) == 8);
	kl_mock_run_for(100);
	CK(rd(0xf0010008u) == 'A' && rd(0xf0010008u) == 'B');
	unsetenv("KL_MMIO_MOCK");
}

int main(void)
{
	void (*const checks[])(void) = {order, held, outside, sleeps, timer, records, typed, looks, turns, returns, stopping, script};
	/* Each in a process of its own, as klc test runs tests. */
	for (size_t k = 0; k < sizeof checks / sizeof *checks; k++) {
		fflush(stdout);
		pid_t pid = fork();
		if (pid == 0) {
			bad = 0;
			kl_mock_begin(&here);
			checks[k]();
			fflush(stderr);
			_exit(bad ? 1 : 0);
		}
		int st;
		waitpid(pid, &st, 0);
		if (st) {
			bad++;
			fprintf(stderr, "check %zu: status %d\n", k, st);
		}
	}
	if (bad)
		return 1;
	puts("mock ok");
	return 0;
}
