(data (Meter state) (Meter (size int) (cells (block (block int)))))
(define M (Meter 42 (let ((b (%alloc 1))) (begin (%store b 0 (%alloc 1)) b))))
(define (note) (%store (%load (%load M 1) 0) 0 7))
(note)
