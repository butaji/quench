(define (collect b n) (let loop ((i 0) (acc 0)) (if (%lt i n) (loop (%add i 1) (%cons b acc)) acc)))
(define (note b n v) (%store (%car (collect b n)) 0 v))
(define (go b) (note b 2 5))
(go (fill-block 1 0))
