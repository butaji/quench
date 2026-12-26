(sig slots-new (-> () Slots))
(define (slots-new) (Slots (%alloc 4)))
(define (go b) (let ((t (slots-new))) (begin (slot-put t 0 b) (%store (slot-get t 0) 0 7))))
(go (%alloc 1))
