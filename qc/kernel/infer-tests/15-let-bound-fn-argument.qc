; :: int [-inf, +inf] {} | local, local
(let ((inc (fn (y) (%add y 1))) (twice (fn (g x) (g (g x))))) (twice inc 3))
