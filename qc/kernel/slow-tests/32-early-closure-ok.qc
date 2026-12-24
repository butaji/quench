(define (box-of v) (make-block v))
(let ((BOX (box-of 5)) (G (list (fn (x) (%add x (%load BOX 0)))))) ((%car G) 1))
