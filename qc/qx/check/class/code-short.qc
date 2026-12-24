(after openings/code.qc)
(define (made c a) (-> (Code Code) Code) `(if ,c ,a))
(made 1 2)
