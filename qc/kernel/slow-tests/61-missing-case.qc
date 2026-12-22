(data (Expr list) (Num (value int)) (Neg (of Expr)) ((Op = + -) (left Expr) (right Expr)))
(define (value e) (match e ((Num v) v) ((Neg x) (- 0 (value x)))))
(value (Num 1))
