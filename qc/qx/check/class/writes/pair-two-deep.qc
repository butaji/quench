(define (note b v) (let ((p (%cons (%cons b 0) 1))) (%store (%car (%car p)) 0 v)))
(note (%alloc 1) 5)
