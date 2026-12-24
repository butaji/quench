(after openings/code.qc)
(define (made a b) (-> (Code Code) Code) (list (quote %add) a b))
(made 1 2)
