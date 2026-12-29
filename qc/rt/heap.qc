;; HEAP: Lua's words, objects, and the collector that copies all that is alive.
;;
;; A word: 0 is nil. The upper 16 bits are the tag: 0 an address, 1..0xfff9 a float (its bits + 2^48), and the ones below.
;; An object: header, then words. Header = kind (odd) + first * 2^8 + bytes * 2^16; from word `first` on all words are values, those before are
;; plain; first = PLAIN: all are plain; first = NUMBERS + n: values from word 1 on, and the last n words are plain. So the collector needs no kinds. A header of a moved object is its new address, which is even.
(def TAG 48)
(def T-BOOL 0xfffe)
(def T-INT 0xffff)
(def ONE-TAG (<< 1 TAG))
(def LOW-48 (- ONE-TAG 1))
;; The wide constant that is needed most often: a machine with a register to spare keeps it there.
(def AT-HAND (<< T-INT TAG))
;; Right below it, so that one short step from there makes them.
(def FALSE (- AT-HAND 1))
(def TRUE (- AT-HAND 2))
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
(def K-ARRAY 15)
(def K-SLOTS (+ K-INSIDE MOVED-OUT))   ; the slots of a table that has outgrown those
(def K-WITHIN (+ K-ARRAY PART))   ; a list that was made with its table and lies in it, behind the slots
;; What lies in a table has in place of `first` how many words it is from the table's start.
(def (lies-in-table? h) (= (& h (| PART MOVED-OUT)) PART))
(def (object-word? (v val)) (u< (- (int v) 1) LOW-48))
(def (raw-kind (v val)) (if (object-word? v) (load1 v 0) 0))
;; Query IDs for `facts-say` (answered by `heard` in lua/facts.qc).
(def F-PLACE 0)
(def F-META 1)
(def F-PLAIN 2)
(def F-NAME 3)
(def F-HAS-INDEX 4)
(def F-STR-METHOD 5)
(def F-META-METHOD 6)
(def F-EQ-OR-META 8)
(def F-SLOTS-AT 10)
(def F-VERSION 14)
(def F-LIST-AT 18)
(def F-WALKS 16)
(def F-SLOT-TYPE 20)
;; A number cannot be a string or list, but it can be a boxed integer.
(def (number-or-plain? (v val)) (= (facts-say F-PLAIN v v) 1))
(def (kind-of (v val)) (if (number-or-plain? v) 0 (raw-kind v)))
(def (boxed? (v val)) (if (number-or-plain? v) (object-word? v) (= (raw-kind v) K-INT)))
(def (size-of (v val)) (>> (load8 v 0) 16))
(def PLAIN 255)
(def NUMBERS 128)
(def (header kind first bytes) (| kind (<< first 8) (<< bytes 16)))

;; THE HEAP is three spaces of the same size, one behind the other. New objects are made in the middle one. A collection copies what is alive of them
;; and of the older ones, which lie on one side of it, to the other side. So the same pages are used again and again, and Linux is asked for none twice.
;; Free, limit, where the two spaces with objects begin and their bytes, bottom of the stack of values, number of collections, new free while
;; copying; where the older objects begin and end; the first and the end of the objects that a finished program starts from: they stay where they
;; are, and all that they lead to is alive; where the three spaces begin, how many bytes of new objects bring the next collection.
(room HEAP 104)
(def INITIAL (<< 1 16))
(def SPARE (<< 1 20))
;; words outside the heap that hold values: the runtime's own, then the constants of each function
(room ROOTS 512)
(def (map-room bytes) (sys 9 0 bytes 3 0x4022 -1 0))
(def (heap-start) (do (store8 HEAP 32 (vals)) (let (size (<< 1 26) at (map-room (* 3 size))) (spaces! at size at at INITIAL))))
(def (spaces! at size old end bytes)
  (let (new (+ at size) bytes (min bytes (- size SPARE)))
    (store8 HEAP 0 new) (store8 HEAP 8 (+ new bytes)) (store8 HEAP 16 (min old new)) (store8 HEAP 24 (* 2 size))
    (store8 HEAP 56 old) (store8 HEAP 64 end) (store8 HEAP 88 at) (store8 HEAP 96 bytes) 0))

;; A new object holds nothing yet, but for a string (see str-room). Its room is cleared here, in steps of 32 bytes, where the next stores find it at hand.
(def (empty p bytes)
  (do (store8 p 8 0) (store8 p 16 0) (store8 p 24 0)
      (if (> bytes 32) (do (four p 32) (if (> bytes 64) (do (four p 64) (if (> bytes 96) (do (four p 96) (if (> bytes 128) (rec go (q (+ p 128) end (+ p bytes)) (if (< q end) (do (four q 0) (go (+ q 32) end))))))))))) 0))
(def (four p at) (do (store8 (+ p at) 0 0) (store8 (+ p at) 8 0) (store8 (+ p at) 16 0) (store8 (+ p at) 24 0) 0))
(born (object kind first bytes) val
  (let (p (load8 HEAP 0) q (+ p bytes))
    (if (<= q (load8 HEAP 8))
      (do (store8 HEAP 0 q) (store8 p 0 (header kind first bytes)) (if (!= kind K-STR) (empty p bytes)) (val p))
      (do (collect bytes) (object kind first bytes)))))
(def (room-for kind first bytes own) val (if own (object kind first bytes) (let (p (take bytes)) (do (store8 p 0 (header kind first bytes)) (val p)))))
;; The newest object only gets longer: nothing lies behind it yet.
(def (grow-object (b val) had more)
  (let (end (+ (int b) had))
    (if (and had (= end (load8 HEAP 0)) (<= (+ end more) (load8 HEAP 8)))
      (do (store8 HEAP 0 (+ end more)) (clear-ahead end more) (store8 b 0 (+ (load8 b 0) (<< more 16))) 1)
      0)))
;; An object without values as one that never moves, so that a program can name it as a constant: it lies in the program's memory.
(def (lasts? (v val)) (or (= v 0) (!= (tag-of v) 0) (not (or (u< (- (int v) (load8 HEAP 16)) (load8 HEAP 24)) (and (>= (int v) (load8 HEAP 72)) (< (int v) (load8 HEAP 80)))))))
;; v is nil or an object of this kind.
(born (known-as kind (v val)) val v)
(def (word-block kind n) val (object kind 1 (+ 8 (* 8 n))))
(def (block-room (b val)) (if (= b 0) 0 (- (>> (size-of b) 3) 1)))
(def (roomy? (b val) n) (<= (<< (+ n 2) 19) (load8 b 0)))   ; n is below its room: one look at the header

;; Copies all that ROOTS, the objects that stay and the stack from STACK on lead to, one behind the other from TO on. Gives the end.
(def (survivors to stack)
  (do
    (store8 HEAP 48 to)
    (updated ROOTS (+ ROOTS 512) 0)
    (updated stack (vals) 0)
    (let (p (load8 HEAP 72)) (updated p p (+ HEAP 80)))
    (updated to to (+ HEAP 48))))
;; Update words up to Q, then scan the objects up to the limit pointed to by END. Copying may advance that limit.
;; Lists carry a tag. A number may look like an address below its tag.
(def (update-word at from size)
  (let (w (load8 at 0) p (& w LOW-48))
    (if (u< (- p from) size) (update-moved at p (- w p)))))
(def (update-moved at p tag) (if (or (= tag 0) (= tag (<< T-MANY TAG))) (store8 at 0 (| tag (carried p)))))
(def (updated at q end)
  (let (from (load8 HEAP 16) size (load8 HEAP 24))
    (rec go (at at end-of q q q)
      (if (<= (+ at 32) end-of)
        (do (update-word at from size) (update-word (+ at 8) from size) (update-word (+ at 16) from size) (update-word (+ at 24) from size)
          (go (+ at 32) end-of q))
        (if (< at end-of)
          (do (update-word at from size) (go (+ at 8) end-of q))
          (if (and end (< q (load8 end 0)))
            (let (h (load8 q 0) next (+ q (>> h 16)) first (load1 q 1))
              (if (< first NUMBERS) (go (+ q (* 8 first)) next next)
                (= first PLAIN) (go next next next)
                (go (+ q 8) (- next (* 8 (- first NUMBERS))) next)))
            q))))))
;; Every object has a header. Copy at least one 32-byte block, including any padding past its end.
(def (copy-ahead to from n)
  (rec go (q to p from end (+ from n))
    (if (< (+ p 128) end)
      (do (store8 (+ q 0) 0 (load8 (+ p 0) 0)) (store8 (+ q 8) 0 (load8 (+ p 8) 0)) (store8 (+ q 16) 0 (load8 (+ p 16) 0)) (store8 (+ q 24) 0 (load8 (+ p 24) 0))
               (store8 (+ q 32) 0 (load8 (+ p 32) 0)) (store8 (+ q 40) 0 (load8 (+ p 40) 0)) (store8 (+ q 48) 0 (load8 (+ p 48) 0)) (store8 (+ q 56) 0 (load8 (+ p 56) 0))
               (store8 (+ q 64) 0 (load8 (+ p 64) 0)) (store8 (+ q 72) 0 (load8 (+ p 72) 0)) (store8 (+ q 80) 0 (load8 (+ p 80) 0)) (store8 (+ q 88) 0 (load8 (+ p 88) 0))
               (store8 (+ q 96) 0 (load8 (+ p 96) 0)) (store8 (+ q 104) 0 (load8 (+ p 104) 0)) (store8 (+ q 112) 0 (load8 (+ p 112) 0)) (store8 (+ q 120) 0 (load8 (+ p 120) 0)) (go (+ q 128) (+ p 128) end))
      (do (store8 q 0 (load8 p 0)) (store8 q 8 (load8 p 8)) (store8 q 16 (load8 p 16)) (store8 q 24 (load8 p 24))
          (if (< (+ p 32) end) (go (+ q 32) (+ p 32) end))))))
(def (clear-ahead p n)
  (rec go (q p end (+ p n))
    (if (<= (+ q 256) end)
      (do (store8 (+ q 0) 0 0) (store8 (+ q 8) 0 0) (store8 (+ q 16) 0 0) (store8 (+ q 24) 0 0)
          (store8 (+ q 32) 0 0) (store8 (+ q 40) 0 0) (store8 (+ q 48) 0 0) (store8 (+ q 56) 0 0)
          (store8 (+ q 64) 0 0) (store8 (+ q 72) 0 0) (store8 (+ q 80) 0 0) (store8 (+ q 88) 0 0)
          (store8 (+ q 96) 0 0) (store8 (+ q 104) 0 0) (store8 (+ q 112) 0 0) (store8 (+ q 120) 0 0)
          (store8 (+ q 128) 0 0) (store8 (+ q 136) 0 0) (store8 (+ q 144) 0 0) (store8 (+ q 152) 0 0)
          (store8 (+ q 160) 0 0) (store8 (+ q 168) 0 0) (store8 (+ q 176) 0 0) (store8 (+ q 184) 0 0)
          (store8 (+ q 192) 0 0) (store8 (+ q 200) 0 0) (store8 (+ q 208) 0 0) (store8 (+ q 216) 0 0)
          (store8 (+ q 224) 0 0) (store8 (+ q 232) 0 0) (store8 (+ q 240) 0 0) (store8 (+ q 248) 0 0) (go (+ q 256) end))
      (rec one (q q) (if (< q end) (do (store8 q 0 0) (store8 (+ q 8) 0 0) (store8 (+ q 16) 0 0) (store8 (+ q 24) 0 0) (one (+ q 32))))))))
;; Behind the top of the stack of values lies what calls that are over have left. New ones find it in their registers, so it goes now, while it is
;; known that nothing reads it. Each of those calls began with its function, so whoever finds only 0 for longer than any of them is past the last.
(def LONGEST-FRAME (<< 1 14))
(def (clear-above from)
  (rec go (p from end (+ from LONGEST-FRAME))
    (if (< p end)
      (if (| (load8 p 0) (load8 p 8) (load8 p 16) (load8 p 24))
        (do (store8 p 0 0) (store8 p 8 0) (store8 p 16 0) (store8 p 24 0) (go (+ p 32) (+ p LONGEST-FRAME)))
        (go (+ p 32) end)))))
;; Keep a small budget while survivors fit in half of it. Grow with live data, leaving SPARE before the next space.
(def (collect want)
  (only-at-run)
  (let (at (load8 HEAP 88) size (>> (load8 HEAP 24) 1) new (+ at size) old (load8 HEAP 56) made (- (load8 HEAP 0) new) used (+ made (- (load8 HEAP 64) old))
        needs (+ used want SPARE) more (> needs size)
        size-then (if more (& (+ needs needs 0xfffff) (- 0 0x100000)) size) at-then (if more (map-room (* 3 size-then)) at)
        to (if (or more (!= old at)) at-then (+ new size)) room (fresh 4096))
    (do
      (store8 room 0 0)
      (let (end (survivors to (load8 HEAP 32)) live (- end to)
            least (if (< live (>> INITIAL 1)) INITIAL (< live (>> SPARE 3)) (>> SPARE 1) SPARE)
            growth (if (>= live SPARE) (* 2 live) 0))
        (do
          (if more (sys 11 at (* 3 size)))
          (clear-above (vals))
          (store8 HEAP 40 (+ 1 (load8 HEAP 40)))
          (if growth (large-pages at-then (* 3 size-then)))
          (spaces! at-then size-then to end (max (max least (load8 HEAP 96)) (+ growth want))))))))
;; Forward what lies in a table through its table. A forwarding address is even.
(def (carried p)
  (let (h (load8 p 0))
    (if (and (& h 1) (lies-in-table? h)) (inside-carried p (<< (& (>> h 8) 255) 3)) (forwarded p h))))
(rare (inside-carried p at) (+ at (forwarded (- p at) (load8 (- p at) 0))))
(def (forwarded p h)
  (if (= (& h 1) 0) h
    (let (to (load8 HEAP 48) n (>> h 16))
      (store8 HEAP 48 (+ to n))
      (copy-ahead to p n)
      (store8 p 0 to)
      to)))
