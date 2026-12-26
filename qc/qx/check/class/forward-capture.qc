(fn (n)
  (let ((first (fn () n)) (value (%add n 1)) (take (fn () value)) (shadow (fn (value) (%cons value n))))
    (%cons (%add (first) (take)) (shadow (quote separate)))))
