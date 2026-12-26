(define (mix-print ask) (-> (data) data)
  (let ((program (kid ask 0)))
    (mixed-image! (kids-from ask 1) (kid ask 4) (whole-mixed (kid program 0) (texts-in (kid program 1)))
      (name-in-term (kid ask 5)) (name-in-term (kid ask 6)))))
mix-print
