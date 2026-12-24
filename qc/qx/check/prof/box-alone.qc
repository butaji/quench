(define (sum n) (if (%lt 0 n) (%add (%shl n 48) (sum (%sub n 1))) 0))
(%cons (sum 3) (quote ()))
