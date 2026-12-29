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
(def K-LAYOUT 9)
(def K-FN 11)
(def K-INT 13)
(def K-ARRAY 15)
(def K-SLOTS 21)   ; the slots of a table that has outgrown those it was made with
(def PART 64)
(def K-WITHIN (+ K-ARRAY PART))   ; a list that was made with its table and lies in it, behind the slots
;; What lies in a table has in place of `first` how many words it is from the table's start.
(def (lies-in-table? h) (& h PART))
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
(def F-INSIDE 22)
(def F-ROUND 36) (def F-STANDS 38)
(def F-CALLEE 24)
(def F-ARITH-RARE 26)
(def F-USUAL 28)
(def F-ALIAS 42)
(def F-FITS 44)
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
;; Free, limit, start and size of the two source spaces, stack bottom, start of all three spaces,
;; next free while copying, bounds of old objects, bounds of the objects the finished program starts with.
(room HEAP 88)
;; ROUNDS of loops give back what they made (lua/rounds.qc): objects from the address HELD-FROM on, but not those from further up, are held by nobody older.
(room HELD-FROM 8)
(def NOTHING-HELD (- (<< 1 47) 1))
(def (kept-from (t val)) (let (new (+ (load8 HEAP 40) (>> (load8 HEAP 24) 1))) (store8 HELD-FROM 0 (min (load8 HELD-FROM 0) (if (u< (- (int t) new) (- (load8 HEAP 0) new)) (int t) 0)))))
(def INITIAL (<< 1 16))
(def SPARE (<< 1 20))
;; words outside the heap that hold values: the runtime's own, then the constants of each function
(room ROOTS 512)
(def (map-room bytes) (sys 9 0 bytes 3 0x4022 -1 0))
(def (heap-start) (do (store8 HEAP 32 (vals)) (let (size (<< 1 26) at (map-room (* 3 size))) (spaces! at size at at INITIAL))))
(def (spaces! at size old end bytes)
  (let (new (+ at size) bytes (min bytes (- size SPARE)))
    (store8 HEAP 0 new) (store8 HEAP 8 (+ new bytes)) (store8 HEAP 16 (min old new)) (store8 HEAP 24 (* 2 size))
    (store8 HEAP 40 at) (store8 HEAP 56 old) (store8 HEAP 64 end) 0))

;; str-room initializes strings. plain-table writes the layout and list before the table can be seen.
(def (empty p bytes kind)
  (if (!= kind K-TABLE) (do (store8 p 8 0) (if (> bytes 16) (store8 p 16 0))))
  (if (> bytes 24) (do (four p 24) (if (> bytes 56) (do (four p 56) (if (> bytes 88) (clear-ahead (+ p 88) (- bytes 88))))))) 0)
(def (four p at) (do (store8 (+ p at) 0 0) (store8 (+ p at) 8 0) (store8 (+ p at) 16 0) (store8 (+ p at) 24 0) 0))
(born (object kind first bytes) val
  (let (p (load8 HEAP 0) q (+ p bytes))
    (if (<= q (load8 HEAP 8))
      (do (store8 HEAP 0 q) (store8 p 0 (header kind first bytes)) (if (!= kind K-STR) (empty p bytes kind)) (val p))
      (do (collect bytes) (object kind first bytes)))))
(def (room-for kind first bytes own) val (if own (object kind first bytes) (let (p (take bytes)) (do (store8 p 0 (header kind first bytes)) (val p)))))
;; Grow the last object up to the physical limit. The next allocation checks the collection budget.
(def (grow-object (b val) had more)
  (let (end (+ (int b) had))
    (if (and had (= end (load8 HEAP 0)) (<= (+ end more) (- (+ (load8 HEAP 40) (load8 HEAP 24)) SPARE)))
      (do (store8 HEAP 0 (+ end more)) (clear-ahead end more) (store8 b 0 (+ (load8 b 0) (<< more 16))) 1)
      0)))
;; An object without values as one that never moves, so that a program can name it as a constant: it lies in the program's memory.
(def (lasts? (v val)) (or (= v 0) (!= (tag-of v) 0) (not (or (u< (- (int v) (load8 HEAP 16)) (load8 HEAP 24)) (and (>= (int v) (load8 HEAP 72)) (< (int v) (load8 HEAP 80)))))))
;; v is nil or an object of this kind.
(born (known-as kind (v val)) val v)
;; One that may be held where nobody looks for an object: a number too large for its word.
(born (kept-object kind first bytes) val (do (store8 HELD-FROM 0 0) (object kind first bytes)))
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
            (let (h (load8 q 0) next (+ q (>> h 16)) first (& (>> h 8) 255))
              (if (< first NUMBERS) (go (+ q (* 8 first)) next next)
                (= first PLAIN) (go next next next)
                (go (+ q 8) (- next (* 8 (- first NUMBERS))) next)))
            q))))))
(def (clear-ahead p n)
  (rec go (q p end (+ p n))
    (if (<= (+ q 256) end)
      (do (four q 0) (four q 32) (four q 64) (four q 96) (four q 128) (four q 160) (four q 192) (four q 224) (go (+ q 256) end))
      (rec one (q q) (if (< q end) (do (four q 0) (one (+ q 32))))))))
;; Behind the top of the stack of values lies what calls that are over have left. New ones find it in their registers, so it goes now, while it is
;; known that nothing reads it. Each of those calls began with its function, so whoever finds only 0 for longer than any of them is past the last.
(def LONGEST-FRAME (<< 1 14))
(def (clear-above from)
  (rec go (p from end (+ from LONGEST-FRAME))
    (if (< p end)
      (if (| (load8 p 0) (load8 p 8) (load8 p 16) (load8 p 24))
        (do (store8 p 0 0) (store8 p 8 0) (store8 p 16 0) (store8 p 24 0) (go (+ p 32) (+ p LONGEST-FRAME)))
        (go (+ p 32) end)))))
;; Allow for both survivor spaces in a 1 MiB working set. As copying gets
;; expensive, give new objects up to four times the live size. When the two
;; copies alone reach 1.25 MiB, resume normal growth with up to 16 MiB extra.
(def (collect want)
  (only-at-run)
  (let (at (load8 HEAP 40) size (>> (load8 HEAP 24) 1) new (+ at size) old (load8 HEAP 56) made (- (load8 HEAP 0) new) used (+ made (- (load8 HEAP 64) old))
        needs (+ used want SPARE) more (> needs size)
        size-then (if more (& (+ needs needs 0xfffff) (- 0 0x100000)) size) at-then (if more (map-room (* 3 size-then)) at)
        to (if (or more (!= old at)) at-then (+ new size)) room (fresh 4096))
    (do
      (store8 room 0 0)
      (let (end (survivors to (load8 HEAP 32)) live (- end to)
            least (>> INITIAL 1)
            target (<< 1 20) limit (+ target (>> target 2))
            room-left (if (<= live least) least
                        (< (* 2 live) limit) (min (* 15 live) (min limit (max (* 4 live) (- target (* 2 live)))))
                        (+ live (min (* 14 live) (<< 1 24))))
            budget (max (+ live (>> live 1) want) room-left))
        (do
          (if more (sys 11 at (* 3 size)))
          (clear-above (vals)) (store8 HELD-FROM 0 0)
          (if (>= budget (<< 1 21)) (large-pages at-then (* 3 size-then)))
          (spaces! at-then size-then to end budget))))))
;; Forward what lies in a table through its table. A forwarding address is even.
(def (carried p)
  (let (h (load8 p 0))
    (if (= (& h 1) 0) h
      (lies-in-table? h) (let (at (<< (& (>> h 8) 255) 3) g (load8 (- p at) 0)) (+ at (if (& g 1) (carried-off (- p at) g) g)))
      (carried-off p h))))
(def (carried-off p h)
  (let (to (load8 HEAP 48) n (>> h 16))
    (store8 HEAP 48 (+ to n))
    (store8 to 0 h) (store8 to 8 (load8 p 8))
    (if (> n 16) (do (store8 to 16 (load8 p 16)) (store8 to 24 (load8 p 24))
      (if (> n 32) (do (copy-four (+ to 32) (+ p 32))
        (if (> n 64) (do (copy-four (+ to 64) (+ p 64))
          (if (> n 96) (copy (+ to 96) (+ p 96) (- n 96)))))))))
    (store8 p 0 to)
    to))
