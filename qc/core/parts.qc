;; PARTS. A function of more rows than one walk can hold goes in parts (lua/parts.qc): each begins at a row and runs from there on to where another begins, or to the
;; end. Only between them its registers stand in memory, those that are still read, and the facts say of each what it brings.
(def MOST-AT-ONCE 4096)
(def (in-parts? (f place)) (> (fn-count f) MOST-AT-ONCE))
(def F-TO-PART 98)      ; which part goes on behind row BASE, -1: this one
(def F-LEFT 100) (def F-FOUND 102)   ; v is what slot BASE of a part is left with, or found with
(def F-GAVE 104)         ; v is what function BASE gave
(def F-HERE 106)        ; the part that is made
(def (part-behind (pc place) (f place)) (if (in-parts? f) (int (told F-TO-PART (val -1) (val (int pc)))) -1))
;; A part is told by a list, for what is read at an address is known: its first row 8, its number 2, its slots 2 each, NONE.
(def (part-number (l place)) (load2 l 8))
(def (part-slots (l place)) place (+ l 10))
(def (slot-key (l place) r) (let (x (load2 l 0)) (if (= x NONE) 0 (= x r) (int l) (slot-key (+ l 2) r))))
(def (argument-left (l place) r (v val)) (let (key (slot-key l r)) (store8 (reg-slot PART-ARGS r) 0 (if key (told F-LEFT v (val key)) (val 0)))))
(def (slots-left (l place) at to)
  (let (r (load2 l 0)) (if (!= r NONE) (do (store8 (reg-slot to r) 0 (told F-LEFT (reg-of at r) (val (int l)))) (slots-left (+ l 2) at to)))))
(def (slots-found (l place) at from)
  (let (r (load2 l 0)) (if (!= r NONE) (do (store8 (reg-slot at r) 0 (told F-FOUND (reg-of from r) (val (int l)))) (slots-found (+ l 2) at from)))))
;; Behind the slots stands in the memory which part comes next, and in the registers, as a number, where that memory is.
(def (goes-to-part p (f place) at)
  (let (n (frame-size f) out (pointer (+ (int (reg-of at n)) HALF)))
    (slots-left (part-slots (pointer p)) at out)
    (store8 (reg-slot out n) 0 (val (part-number (pointer p))))
    -1))
(def (part-entry (f place) out)
  (let (l (pointer (facts-say F-HERE (val 0) (val 0))) from (pointer (load8 l 0)) n (frame-size f) at (frame (+ n 1)))
    (store8 (reg-slot at n) 0 (val (- (int out) HALF)))
    (slots-found (part-slots l) at out)
    (run-outwards (if (= (row-op from) GONE) (+ from ROW) from) at f 1)
    (store8 out 0 (reg-of at 0))
    0))
