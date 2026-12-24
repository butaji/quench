(define (note b v) (let ((c (%copy b))) (%store (%load c 0) 0 v)))
(define (go b) (note (make-block b) 5))
(go (fill-block 1 0))
