/* Memory klc didn't allocate: C's heap, C's static data, a C string. */
#include <stdint.h>
#include <stdlib.h>

static int64_t counts[3] = { 1, 2, 3 };

int64_t *c_counts(void) { return counts; }
int64_t *c_block(int64_t n)
{
	int64_t *p = malloc((size_t)n * sizeof *p);
	for (int64_t i = 0; i < n; i++)
		p[i] = 100 + i;
	return p;
}
void c_release(int64_t *p) { free(p); }
const char *c_name(void) { return "foreign"; }
/* C keeps a pointer Kl gave it, and gives it back. */
static int64_t *kept;
void c_keep(int64_t *p) { kept = p; }
int64_t *c_kept(void) { return kept; }
