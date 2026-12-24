(define (note v) (%store (%seg-ask) 0 v))
(define (go b) (%seg-bind b (fn (u) (note 5))))
(go (fill-block 1 0))
