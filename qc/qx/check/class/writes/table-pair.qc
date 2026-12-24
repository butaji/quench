(define (note b v) (let ((t (make-block (%cons b 0) 9))) (%store (%car (%load t 0)) 0 v)))
(define (go b) (note b 5))
(go (fill-block 1 0))
