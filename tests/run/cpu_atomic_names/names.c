/* C functions named as lib/cpu.kl's and lib/atomic.kl's intrinsics. */
int fence(int x) { return x + 1; }
int tlbp(void) { return 42; }
