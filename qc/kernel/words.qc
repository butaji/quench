(define (op-head? h) (if (%eq? (%kind h) (quote sym)) (%eq (%symbyte h 0) 37) 0))
(define SHARE-SIZE 40)
(define (tsize t) (if (%eq? (%kind t) (quote list)) (%add (tsize (%car t)) (tsize (%cdr t))) 1))
(define (fail msg) (shift abort (list (quote mix-error) msg)))
