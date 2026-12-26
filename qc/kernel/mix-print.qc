(define (mix-print trained ask) (-> ((-> ((seq sym) (seq (seq sym)) (seq sym)) (seq int)) data) data)
  (let ((program (kid ask 0)) (outs (names-in (kid ask 7))))
    (mixed-image!
      (Placing (kid ask 1) (int-part ask 2) (name-in-term (kid ask 4)) (name-in-term (kid ask 5))
        (fn ()
          (if (%null? outs) (quote ()) (trained (names-in (kid ask 6)) (map names-in (all-kids (kid ask 8))) outs))))
      (kid ask 3) (whole-mixed (kid program 0) (texts-in (kid program 1))))))
mix-print
