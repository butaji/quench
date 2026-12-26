(define (rev-slow acc xs) (if (%null? xs) acc (rev-slow (snoc acc (%car xs)) (%cdr xs))))
(rev-slow (quote ()) (quote (1 2 3)))
