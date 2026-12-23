(define (back xs) (if (%null? xs) (%symbytes xs) (let ((r (back (%cdr xs)))) (%symcat r (%car xs)))))
(back (quote (a b c)))
