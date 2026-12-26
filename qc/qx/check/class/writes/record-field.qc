(data Hold (Hold (blk block) (n int)))
(define (note b v) (match (Hold b 1) ((Hold x _) (%store x 0 v))))
(note (%alloc 1) 5)
