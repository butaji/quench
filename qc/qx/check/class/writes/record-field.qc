(data Hold (Hold (blk block) (n int)))
(define (note b v) (match (Hold b 1) ((Hold x _) (%store x 0 v))))
(define (go b) (note b 5))
(go (fill-block 1 0))
