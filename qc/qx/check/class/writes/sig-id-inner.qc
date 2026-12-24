(sig same (-> ((block int)) (block int)))
(define (same b) (if (%lt 0 (%load b 0)) b (%alloc 1)))
(define (go b) (%store (same b) 0 7))
(go (%alloc 1))
