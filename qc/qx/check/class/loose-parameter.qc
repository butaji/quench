(define (first-of t) (-> (_) int) (if (%eq? (%kind t) (quote list)) 1 0))
(first-of (quote (a)))
