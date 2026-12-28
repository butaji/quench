(-> (int) int)
(define (lift v) (%cons v (quote lone)))
(lift 1)
