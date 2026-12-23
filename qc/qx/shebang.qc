(define (no-shebang s) (if (%eq? (%symbyte s 0) 35) (let ((j (%find s (%symbytes (quote (10))) 0))) (%slice s (if (%lt j 0) (%byte-len s) j) (%byte-len s))) s))
