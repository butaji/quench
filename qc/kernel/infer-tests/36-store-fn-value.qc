; :: fn(top) -> int [-inf, +inf] ! {} {State} | local, stored
(let ((c (%alloc 1)) (f (fn (n) (%add n 1)))) (%store c 0 f))
