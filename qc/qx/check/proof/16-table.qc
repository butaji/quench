(define (row i j s) (if (%le j 200) (row i (%add j 1) (%add s (%mul i j))) s))
(define (table i s) (if (%le i 100) (table (%add i 1) (row i 1 s)) s))
(table 1 0)
