(after openings/code.qc)
(define (constant v) (-> (int) Code) (if (%lt v 0) (quote ()) `(quote ,v)))
(head-text (constant 1))
