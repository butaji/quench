(define (part m h) (-> ((or (pair (lits go) (pair int nil)) (pair (lits stay) nil)) (lits go stay)) int) (if (%eq? h (quote go)) (%add 1 (%car (%cdr m))) 0))
