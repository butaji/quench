(define (far c h2) (if (%null? (%load c 1)) (%cons (%and h2 7) h2) (near c h2)))
(define (near c h2) (if (%null? c) (far c h2) h2))
(define (mantissa x) (let ((fr (%and (%fbits x) 4503599627370495))) (%cons (%or fr 4503599627370496) (%xor fr 4503599627370496))))
(list (far (fill-block 2 0) (if (%flt 1.0 1e999) 281383346457382 0)) (mantissa 1.0))
