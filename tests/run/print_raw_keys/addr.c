/* Fixed addresses for tests/run/print_raw_keys: raw pointers that print the
 * same on every target (nothing reads through them). */
#include <stdint.h>
void *kl_test_addr(int64_t a) { return (void *)(uintptr_t)a; }
