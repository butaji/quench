(define (first-in xs) (-> ((seq int)) int) (if (%null? xs) 0 (%car xs)))
(define (both-of x y) (if (%null? x) y (if (%null? y) x (%cons x y))))
(both-of (first-in (%cons 1 (quote ()))) (quote ()))
