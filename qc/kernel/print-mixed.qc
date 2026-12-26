(define (print-mixed ask) (-> (data) data)
  (mixed-image! (placing (kids-from ask 1) (name-in-term (kid ask 5)) (name-in-term (kid ask 6))) (kid ask 4)
    (mixed-in (file-text (name-in-term (kid ask 0))))))
print-mixed
