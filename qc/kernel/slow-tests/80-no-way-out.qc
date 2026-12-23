(define (up n) (%add 1 (up (%add n 1))))
(up 1)
