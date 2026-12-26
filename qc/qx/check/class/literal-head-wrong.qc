(fn (n)
  (let ((p (if (%eq n 0) (%cons (quote count) 1) (%cons (quote text) (quote word)))))
    (if (%eq? (%car p) (quote count)) (%byte-len (%cdr p)) (%byte-len (%cdr p)))))
