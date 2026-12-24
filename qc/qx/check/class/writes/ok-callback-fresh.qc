(sig apply-to (-> ((-> ((block int)) int) (block int)) int))
(define (apply-to f b) (f b))
(define (go n) (apply-to (fn (x) (%load x 0)) (make-block n)))
(go 3)
