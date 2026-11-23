#include <stdint.h>
static int64_t *kept;
void c_keep(int64_t *p) { kept = p; }
int64_t *c_kept(void) { return kept; }
