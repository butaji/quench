(define (squares xs n) (if (%null? xs) n (squares (%cdr xs) (%add n (%mul (%car xs) (%car xs))))))
(define (half xs) (if (%lt (squares xs 0) 4) 0 (%div (squares xs 0) 2)))
(half (quote (1 2 3 4 5)))
