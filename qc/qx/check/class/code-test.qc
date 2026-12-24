(after openings/code.qc)
(define (made c a b) (-> (Code Code Code) Code) (list (quote if) c a b))
(made 1 2 3)
