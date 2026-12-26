(define (note b v) (let ((c (%copy b))) (%store (%load c 0) 0 v)))
(note (held-in (%alloc 1)) 5)
