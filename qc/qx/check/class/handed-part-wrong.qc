(define (part m h) (-> ((or (pair (lits go) (pair int nil)) (pair (lits stay) nil)) (lits go stay)) int) (if (%eq? h (quote go)) (%add 1 (%car (%cdr m))) 0))
(define (main m o) (-> ((or (pair (lits go) (pair int nil)) (pair (lits stay) nil)) (or (pair (lits go) (pair int nil)) (pair (lits stay) nil))) int) (%add (part m (%car m)) (part m (%car o))))
(main (%cons (quote go) (%cons 1 (quote ()))) (%cons (quote stay) (quote ())))
