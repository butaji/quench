; => 3
(define hits 0)
(define (hit) (set! hits (+ hits 1)))
(hit)
(hit)
(hit)
hits
