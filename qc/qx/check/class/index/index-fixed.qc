(define (pads-new a) (let ((b (%alloc 3))) (begin (%store b 0 a) (%store b 1 a) (%store b 2 a) b)))
(define (roomy n) (let ((b (%alloc (%add 2 n)))) (begin (%store b 1 7) (%load b 1))))
(define (main n) (%add (third (pads-new n)) (roomy n)))
(main 1)
