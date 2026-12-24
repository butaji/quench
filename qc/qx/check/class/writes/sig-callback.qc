(sig apply-to (-> ((-> ((block int)) int) (block int)) int))
(define (apply-to f b) (f b))
(define (go b) (apply-to (fn (x) (%store x 0 7)) b))
(go (fill-block 1 0))
