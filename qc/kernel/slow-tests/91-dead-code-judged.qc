(define (idle x) (if (%eq x 0) (no-such-name x) (idler (%sub x 1))))
(define (idler x) (if (%eq x 1) x (idle (%sub x 1))))
1
