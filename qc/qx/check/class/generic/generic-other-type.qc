(define (put-in t k x) (-> ((Tree sym) int sym) (Tree int)) (put t k x))
(first-of (put-in (quote ()) 3 (quote a)))
