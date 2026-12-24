(define (folded st free t) (-> (sxb _ rterm) finished)
  (let ((e (told-round st (known-by st) t)))
    (if (same-code? st t e) (short-names (with-consts st (defined st free t))) (folded st free (living (idle-gone st e))))))
