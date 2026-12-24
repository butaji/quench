(define (note t v) (%store (%load (%car (%cons (%load t 0) 0)) 0) 0 v))
(define (go b) (let ((o (%alloc 1))) (begin (%store o 0 b) (note o 5))))
(go (%alloc 1))
