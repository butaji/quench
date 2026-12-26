(define (summed xs acc) (-> ((seq int) int) int)
  (if (%eq? (%kind xs) (quote list)) (summed (%cdr xs) (%add acc (%car xs))) acc))
