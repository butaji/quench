(define (use n)
  (let ((p (pick n 1 (quote hello))))
    (if (%eq? (%cdr p) (quote count)) (%byte-len (%car p)) (%byte-len (%car p)))))
(use 0)
