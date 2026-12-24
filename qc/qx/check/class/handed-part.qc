(after openings/handed.qc)
(define (main m) (-> ((or (pair (lits go) (pair int nil)) (pair (lits stay) nil))) int) (part m (%car m)))
(main (%cons (quote go) (%cons 1 (quote ()))))
