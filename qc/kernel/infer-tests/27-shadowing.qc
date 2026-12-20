; :: int [3, 3] {}
(let ((f (fn (x) x))) (let ((f (fn (y) (%add y 2)))) (f 1)))
