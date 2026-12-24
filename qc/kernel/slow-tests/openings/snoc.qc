(define (snoc xs x) (if (%null? xs) (list x) (%cons (%car xs) (snoc (%cdr xs) x))))
