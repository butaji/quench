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
(given STEPS-NEXT 16)     ; numbers that are left free behind those a user program can come across: the next, and where they end (core/read.qc)
(def (function)
  (let (n (made))
    (if (not (u< n MOST-FUNCTIONS)) (wrong "too many functions\n"))
    (store8 (fn 0) 0 (+ n 1)) (rec go (i 0) (if (< i FN) (do (store8 (+ (fn n) i) 0 0) (go (+ i 8))))) (gives-between (fn n) LOWEST HIGHEST) n))
(def (take n) (let (at (load8 (fn 0) 8)) (store8 (fn 0) 8 (+ at (align8 n))) at))
(room CUTS 24)   ; where a page begins that only some runs read: how many, then the places (qx/image.qc)
;; Memory of a fixed place outside, which a language keeps for what stays as it is (wasm/types.qc): mix may read it ahead.
(def STAYS-AT (<< 1 43)) (def STAYS-BYTES (<< 1 34))
;; A language may run functions in frames of its own beside the stack (wasm/steps.qc). Who catches what was thrown past them puts back where they stood, and makes an
;; error of a text that was thrown as it is.
(room FRAMES-TOP 8)        ; where the next such frame can be, 0: nobody is in one
(room REF-FRAMES 8)        ; the newest of them that leads into the heap
(room TRAPPED 8)           ; the text that was thrown last: who catches anything can tell it from what others throw
(def (frames-top! at) (store8 FRAMES-TOP 0 at)) (def (ref-frames! at) (store8 REF-FRAMES 0 at)) (def (trapped! text) (store8 TRAPPED 0 text))
(def (rare f) (& (fn-notes (fn f)) RARE))
;; Which definition of a form g is: 0, 1 or 2; 3: none.
(def (part? g) (or (< (form-part g) 3) (!= (& (fn-notes (fn g)) (| TOLD-OF LATE)) 0)))
(def (form-part g) (rec go (i 0) (if (or (= i 3) (and (>= (- g i) FIRST-OWN) (& (fn-notes (fn (- g i))) FORM))) i (go (+ i 1)))))
;; A program that is kept as it stands (qx/keep.qc):
(given KEPT-BEGINS 8)      ; who is told 1 when the process is written down, and 0 when it goes on, or 0
