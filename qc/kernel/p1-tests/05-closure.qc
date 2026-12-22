; => 4 21
(let ((adder (fn (k) (fn (m) (%add k m)))) (twice (fn (f v) (f (f v))))) (fn (x) (twice (adder 10) (%sub x 3))))
