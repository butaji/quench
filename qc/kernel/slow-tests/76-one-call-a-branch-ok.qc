(define (weighed xs n) (if (%null? xs) n (weighed (%cdr xs) (%add n (%mul 3 (%car xs))))))
(define (either yes xs) (if yes (weighed xs 0) (%add 1 (weighed xs 0))))
(either #t (quote (1 2 3)))
