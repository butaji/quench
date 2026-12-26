(data Rule (Rule (act fn)))
(define (note r b) (match r ((Rule f) (f b 5))))
(define (go b) (note (Rule fill1) b))
(go (%alloc 1))
