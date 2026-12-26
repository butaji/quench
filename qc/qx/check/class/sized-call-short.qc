(define (make n)
  (let ((b (%alloc n))) (begin (let fill ((i 0)) (if (%lt i n) (begin (%store b i 0) (fill (%add i 1))) 0)) b)))
(define (main n) (let ((a (make 8)) (b (make (%add 1 1)))) (begin (%store a 7 n) (%load b 2))))
(main 5)
