(define (fill b i n) (fills b) (if (%lt i n) (begin (%store b i 7) (fill b (%add i 1) n)) b))
(define (third b) (if (%eq (%len b) 3) (%add 1 (%load b 3)) 0))
(define (main n) (third (fill (%alloc n) 0 n)))
(main 3)
