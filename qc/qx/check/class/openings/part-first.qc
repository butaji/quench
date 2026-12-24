(define (second r) (-> ((pair int (pair int nil))) int) (%car (%cdr r)))
