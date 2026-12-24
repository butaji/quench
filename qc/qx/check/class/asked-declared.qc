(define (next x) (-> (int) int) (if (%null? x) 1 (%add x 1)))
(next 1)
