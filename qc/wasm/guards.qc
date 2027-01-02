;; THE PROCESSOR CHECKS. Behind a memory of 32 bits nothing is mapped as far as an address and an offset reach, so an access outside fails by itself and the signal
;; becomes the trap. A load is there although nobody reads what it gives, for `happens` does; right before a function is printed that goes wherever somebody else reads it.
(use "wasm/module.qc")
;; FLOATS IN WORDS. A register of a body holds a word, whatever that stands for. One that is only loaded, stored and moved, and that floats come from or go to, is a
;; float itself: so a sum that goes round stays where it is added up. IS says of each register 1: it stays a word, 2: floats meet it.
(room IS-NEW 8)
(def (also (is place) r x) (let (had (load1 is r) new (| had x)) (if (!= had new) (do (store1 is r new) (store8 IS-NEW 0 1)))))
(def (read-as-word p is) (also is (load2 p 0) 1))
(def (read-as-lanes p is) (also is (load2 p 0) 2))
(def (meets-float f r) (if (= (kind-in f r) NUM) 2 1))
(closed (floats-told f)
  (let (n (fn-count f) registers (fn-registers f) is (own (+ registers 8)))
    (rec go (r 0) (if (< r registers) (do (store1 is r (or (< r (fn-params f)) (!= (kind-in f r) INT))) (go (+ r 1)))))
    (rec again ()
      (do (store8 IS-NEW 0 0)
          (rec go (i 0)
            (if (< i n)
              (let (r (row-at (fn-rows f) i) op (row-op r) d (row-d r) a (row-a r))
                (do (case op
                      1 (let (word-d (= (kind-in f d) INT) word-a (= (kind-in f a) INT) x (load1 is d) y (load1 is a))
                          (do (if word-d (also is d (if word-a y (meets-float f a)))) (if word-a (also is a (if word-d x (meets-float f d))))))
                      (0 19 O-HAPPENS) 0
                      O-STORE8 (also is a 1)
                      (let (lanes (packed? op)) (do (operands r (if lanes read-as-lanes read-as-word) (int is) 1) (if (writes op) (also is d (+ lanes 1))))))
                    (go (+ i 1))))))
          (if (load8 IS-NEW 0) (again))))
    (rec go (r 0) (if (< r registers) (do (if (= (load1 is r) 2) (store1 (+ (fn-facts f) (* r FACT)) 6 NUM)) (go (+ r 1)))))))
;; The word C of a word X of a float Y is that of Y itself: so what goes round needs no word, though the last one is asked for behind the loop.
(closed (words-told-of f only)
  (let (n (fn-count f) told (rec go (i 0 any 0)
      (if (= i n) any
        (let (r (row-at (fn-rows f) i) x (row-a r) at (if (and (= (row-op r) O-MOVE) (= (kind-in f x) INT) (= (kind-in f (row-d r)) INT)) (load8 (nth only x) 0) 0)
              made (if (> at 0) (row-at (fn-rows f) (- at 1)) r) y (row-a made) from (if (and (> at 0) (<= at i) (= (row-op made) O-MOVE) (= (kind-in f y) NUM)) (load8 (nth only y) 0) 0))
          (if (and (> from 0) (< from at)) (do (store2 r 4 y) (go (+ i 1) 1)) (go (+ i 1) any))))))
    (if told
      (do (rec go (r 0) (if (< r (fn-registers f)) (let (at (+ (fn-facts f) (* r FACT))) (do (store4 at 0 0) (store2 at 4 0) (go (+ r 1))))))
          (lives f 0)))))
(closed (guards-away f)
  (let (n (fn-count f) size (* 8 (fn-registers f)) only (own size) params (fn-params f))      ; of each register 1 + its only row, or -1
    (clear-wide only size)
    (rec go (r 0) (if (< r params) (do (store8 (nth only r) 0 -1) (go (+ r 1)))))
    (rec go (i 0) (if (< i n) (let (r (row-at (fn-rows f) i)) (do (if (writes (row-op r)) (let (at (nth only (row-d r))) (store8 at 0 (if (load8 at 0) -1 (+ i 1))))) (go (+ i 1))))))
    (words-told-of f only)
    (rec go (i 0)
      (if (< i n)
        (let (r (row-at (fn-rows f) i) x (if (= (row-op r) O-HAPPENS) (row-a r) NONE) at (if (!= x NONE) (+ (fn-facts f) (* x FACT)) (fn-facts f)))
          (do (if (and (!= x NONE) (> (fact-uses at) 1) (> (load8 (nth only x) 0) 0)) (do (store2 r 0 GONE) (store2 at 4 (- (fact-uses at) 1))))
              (go (+ i 1))))))
    (floats-told f)))
