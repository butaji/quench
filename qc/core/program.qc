(use "core/rows.qc")
;; Record 0 holds the function count and the next free address.
(def (fn n) (+ (table) (* n FN)))
(def (number-of-fn f) (>> (- f (table)) FN-BITS))
(def (kept-constant) (load8 (fn 0) 24))
(def (made) (load8 (fn 0) 0))
;; Where the functions of the program begin that a tool works on: those before are its own, and records of its own that no run needs have other data in their place.
(given FIRST-LUA 16)   ; and where the memory begins that its run takes
(def (program-begins) (do (store8 FIRST-LUA 0 (made)) (store8 FIRST-LUA 8 (take 0))))
(def (indexed-function? n) (u< n NONE))   ; a row holds the number in 16 bits: who has a greater one is called through a register
(def MOST-FUNCTIONS (/ TABLE FN))
(def (function)
  (let (n (made))
    (if (not (u< n MOST-FUNCTIONS)) (wrong "too many functions\n"))
    (store8 (fn 0) 0 (+ n 1)) (store8 (fn n) CODE-WORD 0) (gives-between (fn n) LOWEST HIGHEST) n))
(def (take n) (let (at (load8 (fn 0) 8)) (store8 (fn 0) 8 (+ at (align8 n))) at))
(room CUTS 24)   ; where a page begins that only some runs read: how many, then the places (qx/image.qc)
;; Memory of a fixed place outside, which a language keeps for what stays as it is (wasm/types.qc): mix may read it ahead.
(def STAYS-AT (<< 1 43)) (def STAYS-BYTES (<< 1 34))
(def (rare f) (& (fn-notes (fn f)) RARE))
;; Which definition of a form g is: 0, 1 or 2; 3: none.
(def (part? g) (or (< (form-part g) 3) (!= (& (fn-notes (fn g)) (| TOLD-OF LATE)) 0)))
(def (form-part g) (rec go (i 0) (if (or (= i 3) (and (>= (- g i) FIRST-OWN) (& (fn-notes (fn (- g i))) FORM))) i (go (+ i 1)))))
