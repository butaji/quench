(define (mix-print ask) (-> (data) data)
  (let ((program (kid ask 0)))
    (mixed-image! (placing (kids-from ask 1) (name-in-term (kid ask 5)) (name-in-term (kid ask 6))) (kid ask 4)
      (whole-mixed (kid program 0) (texts-in (kid program 1))))))
mix-print
