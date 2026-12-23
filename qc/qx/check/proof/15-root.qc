(define (root x n) (if (%lt n 1) x (root (%fmul 0.5 (%fadd x (%fdiv 2.0 x))) (%sub n 1))))
(root 1.0 30)
