(define (sum-to n acc) (if (%lt n 1) acc (sum-to (%sub n 1) (%add acc n))))
(define (count i n) (if (%lt i (sum-to n 0)) (count (%add i 1) n) i))
(count 0 3)
