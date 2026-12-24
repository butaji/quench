(fills note t)
(define (note t v) (let ((b (%car (%load t 0)))) (%store b 0 v)))
(define (go b) (let ((t (%alloc 1))) (begin (%store t 0 (%cons b 1)) (note t 5))))
(go (%alloc 1))
