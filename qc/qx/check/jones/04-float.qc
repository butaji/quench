(define (newton i x) (if (%lt i 200000) (newton (%add i 1) (%fmul 0.5 (%fadd x (%fdiv 2.0 x)))) x))
(%f2i (%fmul 1000.0 (newton 0 1.0)))
