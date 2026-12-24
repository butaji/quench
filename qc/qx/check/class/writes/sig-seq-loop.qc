(sig all-of-it (-> ((seq (block int)) (seq (block int))) (seq (block int))))
(define (all-of-it xs acc) (if (%null? xs) acc (all-of-it (%cdr xs) (%cons (%car xs) acc))))
(define (go bs) (%store (%car (all-of-it bs (quote ()))) 0 7))
(go (%cons (fill-block 1 0) (quote ())))
