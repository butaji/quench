(after openings/writes-sig-wrap.qc)
(define (go b) (%store (%car (wrap b)) 0 7))
(go (fill-block 1 0))
