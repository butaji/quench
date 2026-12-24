(define (sum-of p) (-> ((tagged (or (pair (lits both) (pair int (pair int nil))) (pair (lits none) nil)) (both) () ())) int) (%add (%car (%cdr p)) (%car (%cdr (%cdr p)))))
(define (start n) (-> (int) int) (sum-of (%cons (quote both) (%cons n (%cons 2 (quote ()))))))
(start 3)
