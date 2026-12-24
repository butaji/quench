(after openings/proof.qc)
(define (cheap a) (-> (int) Term) (list (quote not) a))
(head-of (cheap 1))
