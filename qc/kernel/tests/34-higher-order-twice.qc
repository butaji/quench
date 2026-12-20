; => 7
(let ((twice (fn (f x) (f (f x)))) (inc (fn (x) (%add x 1)))) (twice inc 5))
