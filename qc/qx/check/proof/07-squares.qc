(define (squares i n s) (if (%le i n) (squares (%add i 1) n (%add s (%mul i i))) s))
(squares 1 30000 0)
