(define (only-one m) (-> ((tagged (or (pair (lits one) (pair int nil)) (pair (lits other) nil)) (one))) int) (%car (%cdr m)))
(only-one (quote (other)))
