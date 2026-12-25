(define (size x) (-> ((or int sym nil)) int)
  (if (%eq? (%kind x) (quote int)) (%add x 1)
      (if (%eq? (%kind x) (quote sym)) (%byte-len x) 0)))
(size (quote word))
