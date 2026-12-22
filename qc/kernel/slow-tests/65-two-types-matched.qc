(data (Expr list) (Num (value int)) (Neg (of Expr)) ((Op = + -) (left Expr) (right Expr)))
(data Point (Point (x int) (y int)))
(define (value e) (match e ((Num v) v) ((Point x y) 2) (else 3)))
(value (Num 1))
