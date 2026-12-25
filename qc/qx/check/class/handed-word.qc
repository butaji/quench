(define (part m h) (-> ((or (pair (lits go) (pair int nil)) (pair (lits stay) nil)) (lits go stay)) int) (if (%eq? h (quote go)) (%add 1 (%car (%cdr m))) 0))
(define (main m) (-> ((or (pair (lits go) (pair int nil)) (pair (lits stay) nil))) int) (if (%eq? (%car m) (quote go)) (part m (quote go)) (part m (%car m))))
(main (%cons (quote go) (%cons 1 (quote ()))))
