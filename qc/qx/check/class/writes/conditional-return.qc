(fn (borrowed n)
  (let ((same (fn (b) (if (%eq n 0) b borrowed))))
    (%store (same (%alloc 1)) 0 7)))
