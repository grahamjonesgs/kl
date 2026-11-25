/* The C program of tests/run/c_library_header: each call passes what C
   would, without casts, under -Wall -Werror. */
#include <stdio.h>
#include "kl.h"

_Static_assert(sizeof(struct Wide) == 16 && _Alignof(struct Wide) == 8, "packed(32) is the natural layout");
_Static_assert(sizeof(struct Narrow) == 6 && _Alignof(struct Narrow) == 2, "packed(2)");

int main(void) {
    char *argv[] = { "kl", 0 };
    char *v[4] = { "a", "bb", "ccc", "hello" };
    char *two[2] = { "a", "b" };
    int x = 7;
    int *px = &x;
    int **ppx = &px;
    struct Wide w = { 1, 2 };
    struct Narrow n = { 1, 3 };
    printf("first %c\n", first(argv));
    printf("length %lu\n", (unsigned long)length(&v, 3));
    copy_first(&two);
    printf("copied %s\n", two[0]);
    printf("deep %d\n", deep(&ppx));
    printf("wide %lu %zu\n", (unsigned long)wide_b(&w), sizeof w);
    printf("narrow %u %zu\n", (unsigned)narrow_b(&n), sizeof n);
    return 0;
}
