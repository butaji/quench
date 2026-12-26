(define (use n)
  (let ((p (pick n 1 (quote hello))))
    (if (%eq? (%cdr p) (quote count)) (%add (%car p) 1) (%byte-len (%car p)))))
(use 0)
