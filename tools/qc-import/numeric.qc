;; Expose the value selected by the upstream span optimizer for comparison.
(define (folded-script parsed)
  (let* ((ss (body-of parsed))
         (words (words-tally ss (quote ())))
         (c (span-lets ss ss (quote ()) NO-VARS words)))
    (match c
      ((Numeric own n i)
       (match (num-steps own NO-VARS NO-EXITS (NumGive (NumSlot i)) (NumProg 0 (quote ())))
         ((NumMade step prog) (num-fold-span step (blocks-of prog) i (quote ())))))
      (else (quote ())))))
(list numeric? num-ex num-closed-value NO-VARS cx-bin cx-const js-add-num js-mul-num folded-script)
