(define (note b v)
  (let ((t (%alloc 2))) (begin (%store t 0 (%cons b 0)) (%store t 1 9) (%store (%car (%load t 0)) 0 v))))
(note (%alloc 1) 5)
