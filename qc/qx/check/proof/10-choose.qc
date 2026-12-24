(define (choose n k) (if (%eq k 0) 1 (if (%eq k n) 1 (%add (choose (%sub n 1) (%sub k 1)) (choose (%sub n 1) k)))))
(choose 14 6)
