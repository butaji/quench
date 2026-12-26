(fills use h)
(sig use (-> (Holder sym) int))
(define (use h k) (begin (put! (%load h 0) k 4) (%add (get (%load h 0) k) 1)))
(use (Holder (%alloc 8) 1) (quote a))
