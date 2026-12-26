(define (first-in t) (-> ((Tree sym int)) sym) (first-of t))
(first-in (put (quote ()) 3 (quote a)))
