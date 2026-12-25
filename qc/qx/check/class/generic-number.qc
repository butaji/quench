(data ((Tree v) bare) (NoTree (v nil)) (TreeAt (v (pair (pair int v) (pair (Tree v) (Tree v))))))
(define (first-of t) (-> ((Tree sym int)) sym) (if (%eq? (%kind t) (quote list)) (%cdr (%car t)) (quote none)))
(define (put t k x) (-> ((Tree sym) int sym) (Tree sym)) (%cons (%cons k x) (%cons t (quote ()))))
(first-of (put (quote ()) 3 (quote a)))
