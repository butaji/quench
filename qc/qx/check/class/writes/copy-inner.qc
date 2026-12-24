(define (note b v) (let ((c (%copy b))) (%store (%load c 0) 0 v)))
(define (go b) (let ((o (%alloc 1))) (begin (%store o 0 b) (note o 5))))
(go (%alloc 1))
