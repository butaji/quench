(define (names n) (fill-block n "a"))
(define (main n) (%symcat (%load (names (%add n 1)) 0) "x"))
(main 1)
