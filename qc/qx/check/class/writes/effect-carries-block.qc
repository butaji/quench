(define (ask b) (shift k (%cons (quote put) (%cons b k))))
(define (outer b) (let ((r (reset (begin (ask b) (%cons (quote done) 0))))) (if (%eq? (%car r) (quote put)) (begin (%store (%car (%cdr r)) 0 7) 1) 0)))
(outer (fill-block 1 0))
