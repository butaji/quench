; expect: bound-twice (double-it is defined twice in the one top-level group)
(define (double-it x) (%add x x))
(define (double-it y) (%mul y 2))
(double-it 4)
