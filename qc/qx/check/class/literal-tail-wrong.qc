(fn (n)
  (let ((p (if (%eq n 0) (%cons 1 (quote count)) (%cons (quote word) (quote text)))))
    (if (%eq? (%cdr p) (quote text)) (%byte-len (%car p)) (%byte-len (%car p)))))
