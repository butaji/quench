;; CLASSES. What stands behind an object is a fact, and only a write that changes it pays. A class is a table that is the __index of a metatable, or a
;; metatable with an __index of its own. Once a name was looked for in it, it has a layout that no other table has, whose word 80 holds the numbers of the
;; class in both parts, 2 bytes each. The header of an object with such a metatable tells the class: 0 stands for no metatable, NO-CLASS for one that nobody
;; knows. So one look at the header says which method an object has. Methods stand in CELL-VALUES, which the collector keeps up to date.
(def MOST-CLASSES 512)
(def NO-CLASS 0xffff)
(room CLASS-COUNT 8)
(room CLASS-TURNS MOST-CLASSES)   ; a byte for each: 0 nobody counts on it, else 1 + how often a write has ended that
(def MOST-TURNS 8)
;; What new objects of each class begin with, once one has been settled (js/syntax.qc). It grows with the objects that get more names later.
(def MOST-SETTLED 32)
(room CLASS-LAYOUTS (* 8 MOST-CLASSES))
(def (class-layout c) (+ CLASS-LAYOUTS (<< c 3)))
(def (class-settles c (l val)) (if (u< (- c 1) (- MOST-CLASSES 1)) (store8 (class-layout c) 0 l) 0))
(def (settled-as (l val)) val (let (n (keys-count l)) (wide-enough l (& 0x0888888888888888 (- (<< 1 (shape-at (+ (min n SHAPED) 1))) 1)))))
(closed (class-grows (t val) had (l val))
  (let (c (class-in t) was (if (u< (- c 1) (- MOST-CLASSES 1)) (load8 (class-layout c) 0) 0))
    (if (and was (>= had (keys-count (val was))) (<= (keys-count l) MOST-SETTLED) (not (own? l))) (class-settles c (settled-as l)) 0)))
;; Every site that counts on a class, and how often all of them had to forget.
(given SITES 8)
(room TURN 8)
;; In JS the prototype itself occupies the metadata slot and supplies the class at offset 80.
;; Most metatables hold nothing but __index. One comparison tells them by their layout, which is remembered when the first is met.
(given INDEX-ONLY 8)
(def (classes-on) (if (not JS) (store8 INDEX-ONLY 0 (int (layout-with (loadv ROOTS R-EMPTY) (loadv ROOTS R-INDEX))))))
(def (class-in (t val)) (load2 t 6))
(def (class-put (t val) c) (store2 t 6 c))
(rare (class-given (t val) (m val))
  (if (block-on B-CLASSES)
    (do (class-put t (if (= m 0) 0 (class-known m)))
        (if (load8 (layout-of t) 80) (class-written (layout-of t) (val 0) (val 1))))))
;; What stands behind t is still the same, but it may have a number by now: that turns nothing.
(def (class-told (t val)) (if (block-on B-CLASSES) (let (m (meta-of t)) (class-put t (if (= m 0) 0 (class-known m))))))
(closed (class-known (m val))
  (if JS (class-number m 80) (= (meta-word m) (load8 INDEX-ONLY 0)) (let (h (loadv m FIRST-SLOT)) (class-number h 80)) (class-number m 82)))
(def (class-number (h val) at) (let (c (if (table? h) (load2 (layout-of h) at) 0)) (if c c NO-CLASS)))
;; The number of the class behind t, which gets one now if it can.
(closed (class-wanted (t val))
  (let (m (meta-of t) c (if (= m 0) 0 JS (class-made m 80) (= (meta-word m) (load8 INDEX-ONLY 0)) (class-made (loadv m FIRST-SLOT) 80) (class-made m 82)))
    (class-put t c) c))
(closed (class-made (h val) at)
  (if (not (class-table? h)) NO-CLASS
    (load2 (layout-of h) at) (load2 (layout-of h) at)
    (= (load8 CLASS-COUNT 0) (- MOST-CLASSES 1)) NO-CLASS
    (let (c (+ (load8 CLASS-COUNT 0) 1)) (do (store8 CLASS-COUNT 0 c) (store2 (layout-of h) at c) c))))
;; Can h be a class? Then it has a layout of its own from now on, which isn't shared but lies where the shared ones do.
(closed (class-table? (h val))
  (and (table? h) (not (own? (layout-of h))) (= (inside h) INSIDE)
    (do (if (not (load8 (layout-of h) 80))
          (let (l (layout-of h) n (keys-count l) r (layout-copy l n (max n 4) 0)) (do (store8 r 8 (load8 l 8)) (store8 r 72 (| (load8 r 72) (- LOWEST 1))) (store8 r 80 (<< 1 32)) (layout-set h r))))
        1)))
(def (relied c) (let (p (+ CLASS-TURNS c)) (if (> (load1 p 0) MOST-TURNS) 0 (do (if (not (load1 p 0)) (store1 p 0 1)) 1))))
;; Something is written into a class: only what others found there, or didn't find, was counted on.
(rare (class-written (l val) (old val) (v val))
  (if (and (block-on B-CLASSES) (!= old v) (or JS (= old 0) (function-object? old) (load2 l 82)))
    (do (class-turned (load2 l 80)) (class-turned (load2 l 82)))))
(closed (class-turned c)
  (if (and c (load1 (+ CLASS-TURNS c) 0))
    (do (store1 (+ CLASS-TURNS c) 0 (min 255 (+ (load1 (+ CLASS-TURNS c) 0) 1))) (all-turned))))
;; What a site remembers of nothing yet (lua/ops.qc): no value has that at 8, where nought is the length of the empty text.
(def NOTHING-MET -5)
(closed (all-turned)
  (store8 TURN 0 (+ (load8 TURN 0) 1)) (store8 CELL-COUNT 0 0) (clear-wide CELL-INDEX CELL-INDEX-BYTES)
  (rec go (s (load8 SITES 0))
    (if s (let (next (& (load8 s 40) LOW-48)) (do (store1 s 20 0) (store2 s 18 0) (store8 s 24 NOTHING-MET) (store8 s 32 0) (store8 s 40 0) (go (pointer (- next 1)))))))
  (store8 SITES 0 0)
  (if (load8 TURN-HOOK 0) (call (load8 TURN-HOOK 0))))
(given TURN-HOOK 8)
;; Another __index in a metatable that has one: objects that have it say so nowhere, so no class is relied on any more.
(closed (index-changed)
  (if (relied 0) (do (rec go (c 0) (if (< c MOST-CLASSES) (do (store1 (+ CLASS-TURNS c) 0 (+ MOST-TURNS 1)) (go (+ c 1))))) (all-turned))))
;; Where the cell for name k of class c is noted: 0 if there is none yet.
(def (cell-name c (k val)) (| (<< (int k) 16) c))
(def (cell-key n) (+ CELL-KEYS (<< n 3) -8))
(closed (cell-note name)
  (rec go (h (>> (* name GOLDEN-MULTIPLIER) 48))
    (let (p (+ CELL-INDEX (<< (& h (- (* 2 MOST-CELLS) 1)) 1)) n (load2 p 0))
      (if (or (= n 0) (= (load8 (cell-key n) 0) name)) p (go (+ h 1))))))
(closed (cell-for c (k val) (v val))
  (let (name (cell-name c k) p (cell-note name) n (load2 p 0))
    (if n (class-cell n)
      (let (n (+ (load8 CELL-COUNT 0) 1) at (class-cell n))
        (if (<= n MOST-CELLS)
          (do (store2 p 0 n) (store8 (cell-key n) 0 name) (store8 at 0 v) (store8 CELL-COUNT 0 n) at))))))
;; The cell with what t's classes have under k, or 0 if that isn't known.
(closed (cell-known (t val) (k val))
  (let (c (class-in t))
    (if (or (= (- c 1) (- NO-CLASS 1)) (not (str? k)) (perhaps-in? (layout-of t) k)) 0
      (let (n (load2 (cell-note (cell-name c k)) 0)) (if n (class-cell n) 0)))))
