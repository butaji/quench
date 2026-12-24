(after openings/code.qc)
(define (made n) (-> (Code) Code) (list (quote %alloc) n))
(made 3)
