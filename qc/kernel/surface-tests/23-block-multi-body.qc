; => (25 (((a : Int @ pure) (b : Int @ pure)) Int () ((io))) 6)
(block sum-sq
  (in (a : Int @ pure) (b : Int @ pure))
  (out Int)
  (facts)
  (effects (io))
  (body (+ 0 0) (+ (* a a) (* b b))))
(block twice
  (in (x : Int @ pure))
  (out Int)
  (facts)
  (effects)
  (body (* 2 x)))
(list (sum-sq 3 4) sum-sq-spec (twice 3))
