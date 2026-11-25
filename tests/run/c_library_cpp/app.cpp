// The C++ program of tests/run/c_library_cpp: the header kl.h, from C++.
#include <stdio.h>
#include "kl.h"

static_assert(sizeof(Span) == 8, "two int32_t");

int main() {
    Span s{2, 7};
    printf("width %d\n", width(&s));
    Span t = shift(s, 0, 2);
    printf("shifted %d %d\n", t.new_, t.class_);
    if (t.new_ < 0) {
        give_up(1);
    }
    return 0;
}
