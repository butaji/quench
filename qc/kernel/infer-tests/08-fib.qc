; :: int [-inf, +inf] {} | captured
(let ((fib (fn (n) (if (%lt n 2) n (%add (fib (%sub n 1)) (fib (%sub n 2))))))) (fib 10))
