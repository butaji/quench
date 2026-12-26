(data (Expr list) (Num (value int)) (Neg (of Expr)) ((Op = + -) (left Expr) (right Expr)))
(define (value e)
  (match e
    ((Num v) v)
    ((Neg x) (- 0 (value x)))
    ((Op op l r) (case op ((+) (+ (value l) (value r))) (else (- (value l) (value r)))))
    (else 2)))
(value (Num 1))
