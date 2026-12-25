(sig slots-new (-> () Slots))
(define (slots-new) (let ((a (%alloc 1))) (begin (%store a 0 (%alloc 1)) (Slots a))))
(define (go n) (let ((t (slots-new))) (begin (slot-put t 0 (%alloc 1)) (%store (slot-get t 0) 0 n))))
(go 3)
