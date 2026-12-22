(define (outer x)
  (let ((base (scaled 3)) (factor x) (scaled (fn (k) (%mul k factor))))
    (%add base 0)))
(outer 2)
