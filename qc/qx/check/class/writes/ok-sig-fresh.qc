(after openings/writes-sig-slot.qc)
(define (slots-new) (Slots (make-block (fill-block 1 0))))
(define (go n) (let ((t (slots-new))) (begin (slot-put t 0 (fill-block 1 0)) (%store (slot-get t 0) 0 n))))
(go 3)
