; :: int [-inf, +inf] {State} | captured, captured, captured
(let ((a (%alloc 3)) (fill (fn (i) (if (%lt i 3) (let ((u (%store a i (%mul i 2)))) (fill (%add i 1))) 0))) (sum (fn (i acc) (if (%lt i 3) (sum (%add i 1) (%add acc (%load a i))) acc)))) (let ((z (fill 0))) (sum 0 0)))
