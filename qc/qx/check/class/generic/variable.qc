(define (pick-of a b) (all k v) (-> (k v) k) (if (%null? b) a a))
(define (last-or xs d) (all a) (-> ((seq a) a) a) (if (%null? xs) d (last-or (%cdr xs) (%car xs))))
(define (thrice n) (-> (int) int) (%mul (%mul 3 n) 1))
(%cons (thrice (pick-of 1 (quote x))) (last-or (quote (a b)) (quote c)))
