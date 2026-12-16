A tuple: values of any types side by side, `(1, "a")`, its elements `t.0`, `t.1`; `(x,)` has one. `let (a, b) = t;` and patterns take one apart. `==` compares, `print` writes `(1, "a")`. A tuple holding an owner is an owner (it moves), one holding a view a view (it lives only in parameters, locals and temporaries); one can't hold both. Not across C.

```kl
let t = (3, "three");
let (n, s) = t;
assert_eq(t.0, n);
assert_eq(s, "three");
```