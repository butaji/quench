(define (note b v) (let ((l (%cons 0 (%cons b (%cons 0 0))))) (%store (%car (%cdr l)) 0 v)))
(define (go b) (note b 5))
(go (fill-block 1 0))
