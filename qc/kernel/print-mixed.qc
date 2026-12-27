(define (print-mixed ask)
  (mixed-image! (Placing (kid ask 1) (int-part ask 2) (name-in-term (kid ask 4)) (name-in-term (kid ask 5))) (kid ask 3)
    (all-kids (kid ask 6)) (mixed-in (file-text (name-in-term (kid ask 0))))))
print-mixed
