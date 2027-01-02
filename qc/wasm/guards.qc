;; THE PROCESSOR CHECKS. Behind a memory of 32 bits nothing is mapped as far as an address and an offset reach, so an access outside fails by itself and the signal
;; becomes the trap. A load is there although nobody reads what it gives, for `happens` does; right before a function is printed that goes wherever somebody else reads it.
(use "wasm/module.qc")
(closed (guards-away f)
  (let (n (fn-count f) size (* 8 (fn-registers f)) writes-of (own size))
    (clear-wide writes-of size)
    (rec go (i 0) (if (< i n) (let (r (row-at (fn-rows f) i)) (do (if (writes (row-op r)) (let (at (nth writes-of (row-d r))) (store8 at 0 (+ (load8 at 0) 1)))) (go (+ i 1))))))
    (rec go (i 0)
      (if (< i n)
        (let (r (row-at (fn-rows f) i) x (if (= (row-op r) O-HAPPENS) (row-a r) NONE) at (if (!= x NONE) (+ (fn-facts f) (* x FACT)) (fn-facts f)))
          (do (if (and (!= x NONE) (> (fact-uses at) 1) (= (load8 (nth writes-of x) 0) 1)) (do (store2 r 0 GONE) (store2 at 4 (- (fact-uses at) 1))))
              (go (+ i 1))))))))
