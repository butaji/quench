(after openings/code.qc)
(define (made as) (-> ((seq Code)) Code) (%cons (quote f) as))
(made (list 1 2))
