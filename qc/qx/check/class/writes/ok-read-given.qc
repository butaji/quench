(sig wrap (-> ((block int)) (pair (block int) int)))
(define (wrap b) (%cons b 1))
(define (go b) (%load (make-block (%load (%car (wrap b)) 0)) 0))
(go (make-block 4))
