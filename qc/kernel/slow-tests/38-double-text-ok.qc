(define (twice s n) (if (%lt n 1) s (twice (%symcat s s) (%sub n 1))))
(twice (quote ab) 3)
