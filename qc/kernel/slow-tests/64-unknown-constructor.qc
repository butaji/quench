(data (Expr list) (Num (value int)) (Neg (of Expr)) ((Op = + -) (left Expr) (right Expr)))
(define (value e) (match e ((Num v) v) ((Nig x) 2) (else 3)))
(value (Num 1))
