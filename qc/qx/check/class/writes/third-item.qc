(define (go) (let ((put-all (fn (xs) (if (%null? xs) 0 (begin (%store (%car xs) 0 1) (put-all (%cdr xs)))))) (note (fn (b) (put-all (%cons (%alloc 1) (%cons (%alloc 1) (%cons b (quote ())))))))) (note (%alloc 1))))
(define (put-all xs) (if (%null? xs) 0 (begin (%store (%car xs) 0 1) (put-all (%cdr xs)))))
(define (note b) (put-all (%cons (%alloc 1) (%cons (%alloc 1) (%cons b (quote ()))))))
(note (%alloc 1))
