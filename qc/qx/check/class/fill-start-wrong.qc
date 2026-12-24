(define (names) (fill-block 3 0))
(define (main n) (%symcat (%load (names) 0) "x"))
(main 1)
