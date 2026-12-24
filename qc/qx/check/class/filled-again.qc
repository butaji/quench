(define (mk2 a b) (let ((r (fill-block 2 0))) (begin (%store r 0 a) (%store r 1 b) r)))
(define (main n) (%load (mk2 n 5) 1))
(main 1)
