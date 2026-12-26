(define (use x) (-> ((or int sym nil)) int)
  (let ((a (if (%eq? (%kind x) (quote sym)) (%byte-len x) 0)) (b (if (%eq? (%kind x) (quote sym)) (%byte-len x) 1)))
    (%add a b)))
(use (quote word))
