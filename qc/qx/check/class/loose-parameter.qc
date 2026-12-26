(define (first-of t) (-> (data) int) (if (%eq? (%kind t) (quote list)) 1 0))
(first-of (quote (a)))
