(after openings/handed.qc)
(define (main m o) (-> ((or (pair (lits go) (pair int nil)) (pair (lits stay) nil)) (or (pair (lits go) (pair int nil)) (pair (lits stay) nil))) int) (%add (part m (%car m)) (part m (%car o))))
(main (%cons (quote go) (%cons 1 (quote ()))) (%cons (quote stay) (quote ())))
