(define (tag n) (%shl n 48))
(define (kept n l) (if (%lt 0 n) (kept (%sub n 1) (%cons (tag n) l)) l))
(kept 3 (quote ()))
