(define (mem? x xs) (cond ((%null? xs) #f) ((%eq? x (%car xs)) #t) (else (mem? x (%cdr xs)))))
