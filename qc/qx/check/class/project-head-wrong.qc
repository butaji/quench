(fn (n)
  (let ((p (%cons (quote bad-head) n)))
    (%add (%car p) 1)))
