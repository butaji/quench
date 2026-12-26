(define (apply-all fs b) (if (%null? fs) 0 (begin ((%car fs) b 5) (apply-all (%cdr fs) b))))
(define (go b) (apply-all (list fill1 fill1) b))
(go (%alloc 1))
