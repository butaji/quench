(changes update v%2)
(define (update v%1 v%2) (%slot! v%2 0 (%add (%slot v%1 0) 1)))
(define (main n) (let ((a (%alloc 1)) (b (%alloc 1))) (begin (%slot! a 0 n) (update a b) (%add (%slot b 0) 0))))
(main 41)
