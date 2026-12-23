(define (idle x) (if (%eq x 0) (no-such-name x) (idle (%sub x 1))))
1
