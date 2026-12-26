(fn (n)
  (let ((p (%cons n (quote bad-tail))))
    (%add (%cdr p) 1)))
