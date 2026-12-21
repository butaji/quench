; :: int [-inf, +inf] {} | captured
(let ((gen (fn (n) (shift k (%add n 1))))) (reset (%mul 2 (gen 4))))
