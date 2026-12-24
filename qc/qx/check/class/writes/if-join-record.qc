(data Hold (Hold (blk block) (n int)))
(define (note b v) (match (Hold (if (%lt v 3) (fill-block 1 0) b) 0) ((Hold x _) (%store x 0 v))))
(define (go b) (note b 5))
(go (fill-block 1 0))
