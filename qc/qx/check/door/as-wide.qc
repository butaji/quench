(define (first-or x xs) (-> (a (seq a)) a) (if (%null? xs) x (%car xs)))
(define (say n) (-> (int) int) (begin (first-or "k" (%cons "s" (quote ()))) n))
(say 3)
