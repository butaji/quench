(define (list-of? t) (if (%eq? (%kind t) (quote list)) (if (%null? t) #f #t) #f))
(define (said? x t) (if (list-of? t) (if (said? x (%car t)) #t (said? x (%cdr t))) (%eq? x t)))
(define (unsaid t) (if (list-of? t) (%add (if (said? (%car t) (%cdr t)) 0 1) (unsaid (%cdr t))) 0))
(unsaid (quote (a b a c)))
