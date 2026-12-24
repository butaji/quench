(sig cur (-> () (block int)))
(define (cur) (%seg-ask))
(define (note v) (%store (cur) 0 v))
(%seg-bind (fill-block 1 0) (fn (u) (note 5)))
