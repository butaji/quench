(define (pick x) (if (if (%eq? x 1) (quote #f) x) 1 0))
(define (zero x) (if (if (%eq? x 1) x (quote 0)) 1 0))
(define (text x) (if (if (%eq? x 1) (quote ()) (quote a)) 1 0))
(list (pick 1) (pick 2) (zero 1) (zero 2) (text 1) (text 2))
