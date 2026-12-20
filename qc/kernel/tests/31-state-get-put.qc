; => 12
(let ((get (fn () (shift k (fn (s) ((k s) s))))) (put (fn (v) (shift k (fn (s) ((k 0) v))))) (prog (fn () (let ((x (get))) (let ((u (put (%add x 5)))) (let ((y (get))) (fn (s) (%mul y 2)))))))) ((reset (prog)) 1))
