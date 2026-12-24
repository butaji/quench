(sig rd (-> (block) int))
(define (rd b) (%peek (%addr b)))
(define (main b) (begin (%store b 0 "a") (%add (rd b) 1)))
(main (fill-block 1 0))
