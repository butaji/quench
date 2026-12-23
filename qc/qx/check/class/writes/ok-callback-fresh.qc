(sig apply-to (-> ((-> ((block int)) int) (block int)) int))
(define (apply-to f b) (f b))
(define (go n) (apply-to (fn (x) (%load x 0)) (let ((b (%alloc 1))) (begin (%store b 0 n) b))))
(go 3)
