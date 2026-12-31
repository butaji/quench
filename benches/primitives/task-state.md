# Richards task-state bit test

The C and JavaScript probes call the Richards held-bit predicate with states
from 0 through 7. The explicit guard proves the nonnegative range at the test
site. They return the number of states without the held bit. Counts 0 and 1
return 0 and 1. Count 10,000,000 returns 5,000,000 in C, Quench no-JIT,
Quench default and Quench AOT. C builds with `-O3 -ffp-contract=off -std=c11
-Wall -Wextra -Werror`.

With `0 <= state < 8`, `(state & 4) == 0` is equivalent to `state < 4` because
4 is the highest single-bit mask in that range. The attempted QC identity was
`(x&p)==0 => x<p : -1<x, 0<p, !, x<(p+p)`. It passed the identity checker with
174 identities and 141 proof cases. The QC build passed `tests/run.sh quick`.

The identity did not change the compiled task-state probe image. Both before
and after were 52,080 bytes. At 10,000,000 iterations, the 15-run body medians
were 5.384 ns/iteration before and 5.365 ns/iteration after, a 0.35 percent
difference that does not show a useful change. The exact V8 Richards state
field also did not receive the rewrite. Mutable field writes through the task
object leave the 0..7 range unproved at the later bit test.

A separate source-level V8 probe replaced `(this.state & STATE_HELD) != 0`
with `this.state >= STATE_HELD`. V8's state values stay in 0..7, so the
predicate remains exact. Thirty interleaved processes running 100 complete
schedules measured 39.477 to 38.200 microseconds per schedule, a 3.2 percent
change, while static C measured 26.623 microseconds. This demonstrates a
possible state-range optimization but does not establish a general QC fact.
