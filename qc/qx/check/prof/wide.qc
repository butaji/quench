(if (%flt 1.0 1e999) (define (far c h2) (if (%null? (%load c 1)) (%cons (%and h2 7) h2) (near c h2)))
(define (near c h2) (if (%null? c) (far c h2) h2))
(far (%alloc 2) 281383346457382) 0)
