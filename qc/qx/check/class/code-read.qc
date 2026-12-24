(after openings/code.qc)
(define (made a) (-> (Code) Code) (list (quote %car) a))
(made (quote x))
