(define (names) (fill-block 3 "a"))
(define (main n) (%symcat (%load (names) 0) "x"))
(main 1)
