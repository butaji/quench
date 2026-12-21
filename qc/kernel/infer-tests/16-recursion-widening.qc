; :: int [-inf, +inf] {} | captured
(let ((count (fn (n) (if (%lt n 5) (count (%add n 1)) n)))) (count 0))
