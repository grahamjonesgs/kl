Every atomic operation (`x.load()`, `x.store(v)`, `x.swap(v)`,
`x.compare_exchange(current, new)`, `x.fetch_add(v)` and the other
`fetch_`s, on a `shared` integer or bool, or through a pointer to one:
the guide's chapter 19) is `SeqCst` unless it is given an ordering as
its last argument: `x.load(Ordering.Acquire)`, `x.store(v,
Ordering.Release)`, `x.fetch_add(1, Ordering.Relaxed)`, and
`x.compare_exchange(current, new, Ordering.AcqRel, Ordering.Acquire)`
(the orderings on success and on failure). The ordering is a constant,
as in Rust; a load can't be `Release` or `AcqRel`, a store can't be
`Acquire` or `AcqRel`, and a failure ordering can't be `Release` or
`AcqRel`.