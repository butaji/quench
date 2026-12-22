(data (Expr list) (Num (value int)) (Neg (of Expr)) ((Op = + -) (left Expr) (right Expr)))
(define (value e) (match e ((Num v) v) ((Num v) v) (else 2)))
(value (Num 1))
