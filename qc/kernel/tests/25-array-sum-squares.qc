; => 285
(let ((a (%alloc 10)) (fill (fn (i) (if (%lt i 10) (let ((u (%store a i (%mul i i)))) (fill (%add i 1))) 0))) (sum (fn (i acc) (if (%lt i 10) (sum (%add i 1) (%add acc (%load a i))) acc)))) (let ((u (fill 0))) (sum 0 0)))
