(changes update v%1)
(define (update v%1 v%2) (%slot! v%2 0 (%slot v%1 0)))
(define (main n) (let ((a (%alloc 1)) (b (%alloc 1))) (begin (%slot! a 0 n) (%slot! b 0 n) (update a b) (%slot b 0))))
(main 41)
