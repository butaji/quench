(define (folded st free t) (-> (sxb _ rterm) finished)
  (let ((e (folds st t)))
    (if (same-code? st t e) (short-names (with-consts st (defined st free t))) (folded st free (living (idle-gone st e))))))
(define (folds st t) (-> (sxb rterm) rterm) (told-round st (known-by st) (watched st t (once-named st (loop-work st t)))))
