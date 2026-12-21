; :: int [3, 3] {} | local, local
(let ((f (fn (x) x))) (let ((f (fn (y) (%add y 2)))) (f 1)))
