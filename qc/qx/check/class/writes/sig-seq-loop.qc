(sig all-of-it (-> ((seq (block int)) (seq (block int))) (seq (block int))))
(define (all-of-it acc xs) (if (%null? xs) acc (all-of-it (%cons (%car xs) acc) (%cdr xs))))
(define (go bs) (%store (%car (all-of-it (quote ()) bs)) 0 7))
(go (%cons (%alloc 1) (quote ())))
