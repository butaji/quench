(fn (n)
  (let ((left (%cons n (quote unused)))
        (right (%cons (quote unused) n)))
    (%add (%car left) (%cdr right))))
