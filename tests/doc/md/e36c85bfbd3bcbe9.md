KlaussCPU's own instructions and registers, as intrinsics (milestone H):
`use cpu;`. klc makes each call's code itself: an instruction on
KlaussCPU (MFSR, MTSR, WAIT, DELAYR, DCBZ, the TLB's, SYSCALL), the
cache controller's registers, or on the PC a mock that logs what it
does (as register accesses are logged, chapter 17).

Some need supervisor mode, which only a bare-metal program has: under
Linux (`--target klausscpu-linux`) they are compile errors. User mode
may read `Sr.STATUS`, `Sr.TP` and `Sr.CYCLE` (so `cycle()` works under
Linux), zero a cache line (`dcbz`) and use `fence`. The table:

| Function | Bare metal | Linux | Needs `unsafe` |
|---|---|---|---|
| `mfsr(sr)` | every SR | STATUS, TP, CYCLE | no |
| `mtsr(sr, v)` | every SR but CYCLE | no (TP is musl's thread pointer) | yes |
| `cycle()` | yes | yes | no |
| `wait()`, `delay(n)` | yes | no | no |
| `fence()` | yes | yes | no |
| the cache operations | yes | no | no |
| `dcbz(addr)` | yes | yes | yes |
| `tlbwi()`, `tlbr()`, `tlbp()`, `tlbinv()` | yes | no | yes |
| `syscall(n, a0, ..., a5)` | no (no kernel) | yes | yes |

```kl
use cpu;

fn main() {
    let start = cpu.cycle();
    var x = 0;
    for i in 0..100 {
        x += i;
    }
    print(x, " in ", cpu.cycle() - start, " cycles\n");
}
```