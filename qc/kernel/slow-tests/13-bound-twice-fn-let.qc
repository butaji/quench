(define (pick x)
  (let ((f (fn (y) (%add y 1))) (f (fn (y) (%mul y 2))))
    (f x)))
(pick 5)
