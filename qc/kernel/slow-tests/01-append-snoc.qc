; expect: append-in-loop (rev-slow copies acc with snoc in every pass)
(define (snoc xs x) (if (%null? xs) (list x) (%cons (%car xs) (snoc (%cdr xs) x))))
(define (rev-slow xs acc) (if (%null? xs) acc (rev-slow (%cdr xs) (snoc acc (%car xs)))))
(rev-slow (quote (1 2 3)) (quote ()))
