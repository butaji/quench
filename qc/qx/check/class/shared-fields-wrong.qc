(sig twice (-> (int) (pair (pair int sym) (pair int int))))
(define (twice n) (let ((p (%cons n (quote key)))) (%cons p p)))
(twice 1)
