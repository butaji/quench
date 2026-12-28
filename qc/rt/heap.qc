;; HEAP: Lua's words, objects, and the collector that copies all that is alive.
;;
;; A word: 0 is nil. The upper 16 bits are the tag: 0 an address, 1..0xfff9 a float (its bits + 2^48), and the ones below.
;; An object: header, then words. Header = kind (odd) + first * 2^8 + bytes * 2^16; from word `first` on all words are values, those before are
;; plain; first = PLAIN: all are plain. So the collector needs no kinds. A header of a moved object is its new address, which is even.
(def TAG 48)
(def T-BOOL 0xfffe)
(def T-INT 0xffff)
(def FALSE (<< T-BOOL TAG))
(def TRUE (+ FALSE 1))
(def ONE-TAG (<< 1 TAG))
(def LOW-48 (- ONE-TAG 1))
;; The wide constant that is needed most often: a machine with a register to spare keeps it there.
(def AT-HAND (<< T-INT TAG))
(def (tag-of (v val)) (>> (int v) TAG))
;; A whole number of up to 48 bits is its word but for HALF, so words are added and compared as they are. They are the highest words of all.
(def HALF (<< 1 47))
(def (small? (v val)) (not (u< (int v) AT-HAND)))
(def (int-word n) val (val (- n HALF)))
(def (int48 (v val)) (+ (int v) HALF))
(def (address (v val)) (& (int v) LOW-48))

(def K-STR 1)
(def K-VALS 3)
(def K-BYTES 5)
(def K-TABLE 7)
(def K-INSIDE (+ K-TABLE PART))   ; the slots that were made with a table: they lie in it, INSIDE bytes from its start, and move with it
(def K-LAYOUT 9)
(def K-FN 11)
(def K-INT 13)
;; Known at mix time already: v is a number or nil.
(def (no-object? (v val)) (= (facts-say 2 v v) 1))
(def (kind-of (v val)) (if (no-object? v) 0 (u< (- (int v) 1) LOW-48) (load1 v 0) 0))
(def (size-of (v val)) (>> (load8 v 0) 16))
(def PLAIN 255)
(def (header kind first bytes) (| kind (<< first 8) (<< bytes 16)))

;; free, limit, base, bytes of the mapping, bottom of the stack of values, number of collections, new free while copying; the space that the last
;; collection has emptied, all zeros, and its bytes. SPARE of them keep their pages, and as
;; many more as the next copying needs again, if the program has already had as many pages at once
;; then the first and the end of the objects that a finished program starts from: they stay where they are, and all that they lead to is alive;
;; the most bytes that both spaces have held at once, and that one of them was filled with: it may be filled as far again
(room HEAP 104)
(def INITIAL (<< 1 17))
(def SPARE (* 2 INITIAL))
;; words outside the heap that hold values: the runtime's own, then the constants of each function
(room ROOTS 512)
(def (map-room bytes) (map-at 0 bytes))
(def (map-at at bytes) (sys 9 at bytes 3 0x4022 -1 0))
(def (heap-start)
  (let (size (<< 1 26) p (map-room size))
    (do (store8 HEAP 0 p) (store8 HEAP 8 (+ p INITIAL)) (store8 HEAP 16 p) (store8 HEAP 24 size) (store8 HEAP 32 (vals)) (store8 HEAP 64 0) 0)))

(born (object kind first bytes) val
  (let (p (load8 HEAP 0) q (+ p bytes))
    (if (<= q (load8 HEAP 8))
      (do (store8 HEAP 0 q) (store8 p 0 (header kind first bytes)) (val p))
      (do (collect bytes) (object kind first bytes)))))
;; v is nil or an object of this kind.
(born (known-as kind (v val)) val v)
(def (vals-block n) val (object K-VALS 1 (+ 8 (* 8 n))))
(def (block-room (b val)) (if (= b 0) 0 (- (>> (size-of b) 3) 1)))

;; Copies all that ROOTS, the objects that stay and the stack from STACK on lead to, one behind the other from TO on. Gives the end.
(def (survivors to stack)
  (do
    (store8 HEAP 48 to)
    (updated ROOTS (+ ROOTS 512) 0)
    (updated stack (vals) 0)
    (let (p (load8 HEAP 72)) (updated p p 80))
    (updated to to 48)))
;; Every address of a word from AT up to Q becomes the new one, and those of the objects from Q on, up to what HEAP says at END: that may grow
;; meanwhile. A list of several values has a tag, and a number may look like an address below its tag.
(def (updated at q end)
  (let (from (load8 HEAP 16) size (load8 HEAP 24))
    (rec go (at at q q)
      (if (< at q)
        (let (w (load8 at 0) p (& w LOW-48))
          (if (u< (- p from) size)
            (let (tag (- w p)) (if (or (= tag 0) (= tag (<< T-MANY TAG))) (store8 at 0 (| tag (carried p))))))
          (go (+ at 8) q))
        (and end (< q (load8 (+ HEAP end) 0)))
          (let (h (load8 q 0) next (+ q (>> h 16)) first (& (>> h 8) 255))
            (if (= first PLAIN) (go next next) (go (+ q (* 8 first)) next)))
        q))))
;; 32 bytes at a time, so a few bytes behind the N are written too.
(def (copy-ahead to from n)
  (rec go (i 0)
    (if (< i n)
      (let (q (+ to i) p (+ from i))
        (store8 q 0 (load8 p 0)) (store8 q 8 (load8 p 8)) (store8 q 16 (load8 p 16)) (store8 q 24 (load8 p 24))
        (go (+ i 32))))))
(def (clear-ahead p n)
  (rec go (i 0) (if (< i n) (let (q (+ p i)) (store8 q 0 0) (store8 q 8 0) (store8 q 16 0) (store8 q 24 0) (go (+ i 32))))))
(def (three-quarters n) (- n (>> n 2)))
;; Leave more room when most bytes survive, less when the two spaces together exceed 32 MiB.
(def (collect want)
  (only-at-run)
  (let (from (load8 HEAP 16) used (- (load8 HEAP 0) from) filled (max used (load8 HEAP 96)) size (& (+ (* 3 filled) want want SPARE 0xfffff) (- 0 0x100000)) again (<= size (load8 HEAP 64))
        to (if again (load8 HEAP 56) (map-room size)) size (if again (load8 HEAP 64) size) room (fresh 4096))
    (do
      (store8 room 0 0)
      (if (not again) (if (load8 HEAP 64) (sys 11 (load8 HEAP 56) (load8 HEAP 64))))
      (clear-ahead (survivors to (load8 HEAP 32)) 32)
      (store8 HEAP 56 from) (store8 HEAP 64 (load8 HEAP 24))
      (let (top (load8 HEAP 48) live (- top to)
            least (if (< live (>> INITIAL 2)) INITIAL SPARE)
            extra (if (> (+ used live) (<< 1 25)) (three-quarters live)
                    (and (> live SPARE) (> live (three-quarters used))) (+ live live) live)
            full (max (max least filled) (+ live extra want)) most (max (load8 HEAP 88) (+ used live))
            kept (& (max SPARE (min live (- most full))) (- 0 0x4000)))
        (do
          (clear-ahead from (min used kept))
          (if (> used kept) (emptied from kept (- (load8 HEAP 24) kept)))
          (store8 HEAP 0 top) (store8 HEAP 8 (+ to full)) (store8 HEAP 88 most) (store8 HEAP 96 filled) (store8 HEAP 16 to) (store8 HEAP 24 size)
          (store8 HEAP 40 (+ 1 (load8 HEAP 40))) 0)))))
;; Those pages of the emptied space go back; the addresses stay ours, or all of it goes.
(def (emptied from kept bytes)
  (let (at (+ from kept))
    (do (sys 11 at bytes)
        (let (p (map-at at bytes)) (if (!= p at) (do (sys 11 p bytes) (sys 11 from kept) (store8 HEAP 64 0)))))))
(def (carried p)
  (let (h (load8 p 0))
    (if (= (& h 1) 0) h
      (= (& h 255) K-INSIDE) (+ (carried (- p INSIDE)) INSIDE)
      (let (to (load8 HEAP 48) n (>> h 16))
        (store8 HEAP 48 (+ to n))
        (copy-ahead to p n)
        ;; a table's own slots are most of the addresses that lead into one
        (if (and (= (& h 255) K-TABLE) (> n INSIDE) (= (load8 p 24) (+ p INSIDE))) (store8 to 24 (+ to INSIDE)))
        (store8 p 0 to)
        to))))
