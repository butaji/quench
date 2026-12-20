; => (49 (((x : Int @ pure)) Int ((no-alloc)) ()))
(block sq
  (in (x : Int @ pure))
  (out Int)
  (facts (no-alloc))
  (effects)
  (body (* x x)))
(list (sq 7) sq-spec)
