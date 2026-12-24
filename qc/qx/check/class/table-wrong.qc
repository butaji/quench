(after openings/table.qc)
(define (use h k) (begin (put! (%load h 0) k k) (%add (get (%load h 0) k) 1)))
(use (Holder (fill-block 8 0) 1) (quote a))
