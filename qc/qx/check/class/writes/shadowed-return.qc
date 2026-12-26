(fn (borrowed)
  (let ((same (fn (b) (let ((b borrowed)) b))))
    (%store (same (%alloc 1)) 0 7)))
