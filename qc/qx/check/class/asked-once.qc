(define (first-in xs) (-> ((seq int)) int) (if (%null? xs) 0 (%car xs)))
(define (first-of x) (if (%null? x) 0 (%car x)))
(%add (first-in (%cons 1 (quote ()))) (first-of (%cons 1 (quote ()))))
