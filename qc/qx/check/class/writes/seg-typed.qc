(sig cur (-> () (block int)))
(define (cur) (%seg-ask))
(define (note v) (%store (cur) 0 v))
(%seg-bind (%alloc 1) (fn (u) (note 5)))
