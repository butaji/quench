(data (Two bare) (TwoOf (a int) (b int)))
(sig sum (-> (Two int int) int))
(define (sum o i s) (if (%lt i 100000) (match o ((TwoOf a b) (sum o (%add i 1) (%add s b)))) s))
(sum (TwoOf 1 2) 0 0)
