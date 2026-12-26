(fn (borrowed)
  (let ((same (fn (b) (let ((w (%store b 0 1))) b))))
    (same borrowed)))
