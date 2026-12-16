A seeded pseudo-random generator, xorshift64* (Vigna, 2016): fast, 64 bits of state, good
enough for games, tests and jitter, and the same sequence for the same seed on every target.
Not for keys or anything secret. `below` and `range` have no modulo bias.