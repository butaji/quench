(define (note t v) (%store (%load (%car (%cons (%load t 0) 0)) 0) 0 v))
(define (go b) (note (make-block b) 5))
(go (fill-block 1 0))
