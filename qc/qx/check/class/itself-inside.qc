(define (ring x) (make-block itself% (%cons itself% x)))
(define (main n) (%load (ring n) 1))
(main 1)
