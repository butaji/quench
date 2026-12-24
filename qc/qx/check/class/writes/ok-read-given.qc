(after openings/writes-sig-wrap.qc)
(define (go b) (%load (make-block (%load (%car (wrap b)) 0)) 0))
(go (make-block 4))
