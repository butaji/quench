(after openings/code.qc)
(define (made v) (-> (int) Code) (list (quote quote) v))
(made 1)
