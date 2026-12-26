(data (Meter state) (Meter (size int) (cells (block int))))
(define M (Meter 42 (%alloc 1)))
(define (note i) (let ((v (%load M i))) (if (%eq? (%kind v) (quote block)) (%store v 0 7) 0)))
(note 1)
