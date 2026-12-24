(define (go) (let ((put-all (fn (xs) (if (%null? xs) 0 (begin (%store (%car xs) 0 1) (put-all (%cdr xs)))))) (note (fn (b) (put-all (%cons (fill-block 1 0) (%cons (fill-block 1 0) (%cons b (quote ())))))))) (note (fill-block 1 0))))
(define (put-all xs) (if (%null? xs) 0 (begin (%store (%car xs) 0 1) (put-all (%cdr xs)))))
(define (note b) (put-all (%cons (fill-block 1 0) (%cons (fill-block 1 0) (%cons b (quote ()))))))
(note (fill-block 1 0))
