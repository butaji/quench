(after openings/code.qc)
(define (constant v) (-> (int) Code) (if (%lt v 0) (quote ()) `(quote ,v)))
(define (head-text c) (-> (Code) sym) (if (%eq? (%kind c) (quote list)) (quote made) (quote atom)))
(head-text (constant 1))
