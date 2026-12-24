(define (note b v) (let ((t (%alloc 2))) (begin (%store t 0 (%cons b 0)) (%store t 1 9) (%store (%car (%load t 0)) 0 v))))
(define (go b) (note b 5))
(go (%alloc 1))
