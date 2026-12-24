(fills fill1 b)
(define (fill1 b v) (begin (%store b 0 v) b))
(define (go b) (let ((t (make-block fill1))) ((%load t 0) b 5)))
(go (fill-block 1 0))
