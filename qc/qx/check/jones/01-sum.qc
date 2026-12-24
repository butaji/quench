(define (sum i n s) (if (%le i n) (sum (%add i 1) n (%add s i)) s))
(sum 1 1000000 0)
