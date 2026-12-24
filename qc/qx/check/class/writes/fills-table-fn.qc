(after openings/writes-fills.qc)
(define (go b) (let ((t (make-block fill1))) ((%load t 0) b 5)))
(go (fill-block 1 0))
