(fn (n)
  (let ((same (fn (x) (if (%eq n 0) x x))))
    (%cons (same (quote word)) (%add (same (quote word)) 2))))
