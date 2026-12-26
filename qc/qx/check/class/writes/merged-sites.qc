(let ((put (fn (target) (let ((a (%store target 0 42))) (%store target 0 43)))))
  (fn (borrowed) (put borrowed)))
