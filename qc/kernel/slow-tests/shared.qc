(define (snoc xs x) (if (%null? xs) (list x) (%cons (%car xs) (snoc (%cdr xs) x))))
(define (mem? x xs) (cond ((%null? xs) #f) ((%eq? x (%car xs)) #t) (else (mem? x (%cdr xs)))))
(define (put! c i v) (%poke (%add (%addr c) (%shl i 3)) v))
