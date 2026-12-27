(define (no-moves)
  (let ((bits (gc-st S-BITS)) (base (gc-st S-BASE)))
    (list (%kind (heap-held)) (gc-st S-MOVED) (%read 8 (%add bits (%shr (%sub bits base) 6))))))
(begin (heap-packed (fn () 42)) (begin (heap-packed (heap-held)) (no-moves)))
