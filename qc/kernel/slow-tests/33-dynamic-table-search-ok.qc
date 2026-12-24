(after openings/search.qc)
(define (has-key? x keys) (mem? x keys))
(has-key? (quote b) (quote (a c)))
