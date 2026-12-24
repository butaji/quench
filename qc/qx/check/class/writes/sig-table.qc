(after openings/writes-sig-slot.qc)
(define (slots-new) (Slots (make-block 0 0 0 0)))
(define (go b) (let ((t (slots-new))) (begin (slot-put t 0 b) (%store (slot-get t 0) 0 7))))
(go (fill-block 1 0))
