; expect: early-read (top-level base calls scale, which reads factor, a value of the group bound after base)
(define (scale k) (%mul k factor))
(define base (scale 2))
(define factor 3)
base
