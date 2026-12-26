(define (print-mixed trained ask) (-> ((-> ((seq sym) (seq (seq sym)) (seq sym)) (seq int)) data) data)
  (let ((outs (names-in (kid ask 7))))
    (mixed-image!
      (Placing (kid ask 1) (int-part ask 2) (name-in-term (kid ask 4)) (name-in-term (kid ask 5))
        (if (%null? outs)
          (quote ())
          (fn () (trained (names-in (kid ask 6)) (map names-in (all-kids (kid ask 8))) outs))))
      (kid ask 3) (mixed-in (file-text (name-in-term (kid ask 0)))))))
print-mixed
