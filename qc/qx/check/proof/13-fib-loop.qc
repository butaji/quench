(define (go i a b) (if (%le i 80) (go (%add i 1) b (%add a b)) a))
(go 1 0 1)
