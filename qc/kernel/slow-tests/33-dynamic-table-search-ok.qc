(define (mem? x xs) (cond ((%null? xs) #f) ((%eq? x (%car xs)) #t) (else (mem? x (%cdr xs)))))
(define (has-key? x keys) (mem? x keys))
(has-key? (quote b) (quote (a c)))
