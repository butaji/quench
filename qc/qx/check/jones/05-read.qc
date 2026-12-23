(sig sum (-> ((pair int int) int int) int))
(define (sum o i s) (if (%lt i 100000) (sum o (%add i 1) (%add s (%cdr o))) s))
(sum (%cons 1 2) 0 0)
