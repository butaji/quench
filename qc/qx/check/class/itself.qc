(define (ring x) (make-block itself% x))
(define (main n) (%load (%load (ring n) 0) 1))
(main 1)
