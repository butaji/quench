(use "grammar/words.qc")
;; Rebuild the experimental immutable list once during initialization.
(closed (x-list-from-words table n)
  (rec go (i n back RT-NIL)
    (if i (go (- i 1) (rt-pair (load4 (+ table (* 4 (- i 1))) 0) back)) back)))
