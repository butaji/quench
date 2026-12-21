; :: int [-inf, +inf] {} | local, local
(let ((twice (fn (g x) (g (g x))))) (twice (fn (y) (%add y 1)) 3))
