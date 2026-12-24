(define (note b v) (let ((p (%cons (%cons b 0) 1))) (%store (%car (%car p)) 0 v)))
(define (go b) (note b 5))
(go (fill-block 1 0))
