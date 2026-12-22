(define (op-head? h) (if (%eq? (%kind h) (quote sym)) (%eq (%symbyte h 0) 37) 0))
