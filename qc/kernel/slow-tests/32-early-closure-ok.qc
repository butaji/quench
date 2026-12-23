(define (box-of v) (let ((b (%alloc 1))) (begin (%store b 0 v) b)))
(let ((BOX (box-of 5)) (G (list (fn (x) (%add x (%load BOX 0)))))) ((%car G) 1))
