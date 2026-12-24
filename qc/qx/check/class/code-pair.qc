(after openings/code.qc)
(define (made a b) (-> (Code Code) Code) (list (quote %cons) a b))
(made 1 2)
