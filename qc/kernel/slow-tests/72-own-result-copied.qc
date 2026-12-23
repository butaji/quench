(define (join xs) (if (%null? xs) "" (%symcat (%car xs) (join (%cdr xs)))))
(join (quote (a b c)))
