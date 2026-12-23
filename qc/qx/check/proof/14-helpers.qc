(define (square x) (%mul x x))
(define (norm a b) (%add (square a) (square b)))
(define (far n) (if (%lt n 1) 0 (%add (norm n (%add n 1)) (far (%sub n 1)))))
(far 50)
