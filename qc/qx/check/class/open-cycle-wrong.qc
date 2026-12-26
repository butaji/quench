(fn (n)
  (let ((word (quote captured)))
    (let ((left (fn (x) (if (%lt x 1) word (right (%sub x 1))))) (right (fn (x) (left x))) (through (fn (x) (right x))))
      (%add (through n) 1))))
