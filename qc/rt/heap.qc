;; HEAP: Lua's words, objects, and the collector that copies all that is alive.
;;
;; A word: 0 is nil. The upper 16 bits are the tag: 0 an address, 1..0xfff9 a float (its bits + 2^48), and the ones below.
;; An object: header, then words. Header = kind (odd) + first * 2^8 + bytes * 2^16 + class * 2^48; from word `first` on all words are values, those before are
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
(def K-LISTED 19)   ; one that gets its arguments as one list
(def (is-function s) (or (= (& s 255) K-FN) (= (& s 255) K-LISTED)))
(def K-INT 13)
(def K-ARRAY 15)
(def K-SLOTS 21)   ; the slots of a table that has outgrown those it was made with
(def K-THREAD 23)
(def PART 64)
(def K-WITHIN (+ K-ARRAY PART))   ; a list that was made with its table and lies in it, behind the slots
;; What lies in a table has in place of `first` how many words it is from the table's start.
(def (lies-in-table? h) (& h PART))
(def (object-word? (v val)) (u< (- (int v) 1) LOW-48))
(def (raw-kind (v val)) (if (object-word? v) (load1 v 0) 0))
(def (function-object? (v val)) (is-function (raw-kind v)))
(def (closure-kind n) (if (& (fn-notes (fn n)) LISTED) K-LISTED K-FN))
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
(def F-BEHIND 30) (def F-BEHELD 32)
(def F-USUAL 28)
(def F-ALIAS 42)
(def F-FITS 44)
(def F-NUMBERED 52) (def F-ENDS-WITH 54) (def F-NEAR-END 56)
(def F-TURN 46)
(def F-UNWRITTEN 48)
(def F-BOOL 50)
;; A number cannot be a string or list, but it can be a boxed integer.
(def (number-or-plain? (v val)) (= (facts-say F-PLAIN v v) 1))
(def (kind-of (v val)) (if (number-or-plain? v) 0 (raw-kind v)))
(def (boxed? (v val)) (if (number-or-plain? v) (object-word? v) (= (raw-kind v) K-INT)))
(def (size-of (v val)) (load4 v 2))
(def PLAIN 255)
(def NUMBERS 128)
(def COMPACT 64)   ; + n: a table with one word in front of its values (rt/table.qc), and the last n words are plain
(def (header kind first bytes) (| kind (<< first 8) (<< bytes 16)))

;; Collection copies survivors between the two outer spaces. Allocate behind them when
;; everything fits in INITIAL. Larger rounds reuse the middle space for new objects.
;; Free, limit, start and size of the two source spaces, stack bottom, start of all three spaces,
;; next free while copying, bounds of old objects, bounds of the objects the finished program starts with, start of new objects.
(room HEAP 104)
;; ROUNDS of loops give back what they made (lua/rounds.qc): objects from the address HELD-FROM on, but not those from further up, are held by nobody older.
(room HELD-FROM 8)
(def NOTHING-HELD (- (<< 1 47) 1))
(def (has-rounds?) (!= (facts-say F-ROUND (val -1) (val 0)) 0))
(def (kept-from (t val))
  (if (has-rounds?)
    (let (new (load8 HEAP 96))
      (store8 HELD-FROM 0 (min (load8 HELD-FROM 0) (if (u< (- (int t) new) (- (load8 HEAP 0) new)) (int t) 0))))
    0))
(def INITIAL (<< 1 14))
;; Each half can hold the live set and new objects. Leave one word for the two-word copy of a header-only object.
(def HALF-SPACE (>> INITIAL 1))
(def FIRST-BUDGET (- HALF-SPACE 8))
(def SPARE (<< 1 20))
;; words outside the heap that hold values: the runtime's own, then the constants of each function
(def ROOT-CAPACITY 512)
(room ROOTS ROOT-CAPACITY)
(def ROOT-SIZE (+ HEAP 88))   ; only the fixed roots and those made by specialization
(def (root-bytes) (load8 ROOT-SIZE 0))
;; What methods of classes are (rt/class.qc).
(def MOST-CELLS 128)
(room CELL-COUNT 8)
;; Cell numbers start at one. Separate arrays let QX pack them with small globals.
(def CELL-INDEX-BYTES (* 4 MOST-CELLS))
(room CELL-VALUES (* 8 MOST-CELLS))
(room CELL-KEYS (* 8 MOST-CELLS))
(room CELL-INDEX CELL-INDEX-BYTES)
(def (class-cell n) (+ CELL-VALUES (<< n 3) -8))
(def (map-room bytes) (sys 9 0 bytes 3 0x4022 -1 0))
(def SPACE-SIZE (<< 1 26))
(def (moving-objects from end) (store8 HEAP 16 from) (store8 HEAP 24 (- end from)))
(def (spaces! at size old end bytes)
  (let (middle (+ at size) small (<= bytes INITIAL)
        new (if small end middle) limit (if small (+ old bytes) (+ new (min bytes (- size SPARE)))))
    (store8 HEAP 0 new) (store8 HEAP 96 new) (store8 HEAP 8 limit) (store8 HEAP 16 (if (< old middle) at middle)) (store8 HEAP 24 (* 2 size))
    (store8 HEAP 40 at) (store8 HEAP 56 old) (store8 HEAP 64 end) 0))

(rare (more-room bytes) (do (collect bytes) (reserve-object bytes)))
(def (reserve-object bytes)
  (let (p (load8 HEAP 0) q (+ p bytes))
    (if (<= q (load8 HEAP 8)) (do (store8 HEAP 0 q) p) (more-room bytes))))
;; The constructor writes the prefix before publishing. Only the remaining words need zeroing.
(born (allocate-as kind h bytes prefix) val
  (let (p (reserve-object bytes))
    (store8 p 0 h)
    (if (> bytes prefix) (clear-bytes (+ p prefix) (- bytes prefix))) (val p)))
(born (allocate kind first bytes prefix) val (allocate-as kind (header kind first bytes) bytes prefix))
(born (allocate-wide kind first bytes prefix) val
  (let (p (reserve-object bytes))
    (store8 p 0 (header kind first bytes))
    (if (> bytes prefix) (clear-wide (+ p prefix) (- bytes prefix))) (val p)))
(born (object kind first bytes) val (allocate kind first bytes 8))
(def (room-for kind first bytes own) val (if own (object kind first bytes) (let (p (take bytes)) (do (store8 p 0 (header kind first bytes)) (val p)))))
(def (allocation-end) (+ (load8 HEAP 96) (- (>> (load8 HEAP 24) 1) INITIAL)))
;; Keep small rounds inside the shared page. In the middle space the next allocation checks the budget.
(closed (grow-object (b val) had more)
  (let (end (+ (int b) had) new (load8 HEAP 96))
    (if (and had (= end (load8 HEAP 0)) (> end new)
             (<= (+ end more) (if (= new (load8 HEAP 64)) (load8 HEAP 8) (- (allocation-end) SPARE))))
      (do (store8 HEAP 0 (+ end more)) (clear-wide end more) (store8 b 0 (+ (load8 b 0) (<< more 16))) 1)
      0)))
;; An object without values as one that never moves, so that a program can name it as a constant: it lies in the program's memory.
(def (lasts? (v val)) (or (= v 0) (!= (tag-of v) 0) (not (or (u< (- (int v) (load8 HEAP 16)) (load8 HEAP 24)) (and (>= (int v) (load8 HEAP 72)) (< (int v) (load8 HEAP 80)))))))
;; v is nil or an object of this kind.
(born (known-as kind (v val)) val v)
(def (word-block kind n) val (object kind 1 (+ 8 (* 8 n))))
(def (block-room (b val)) (if (= b 0) 0 (- (>> (size-of b) 3) 1)))
(def (roomy? (b val) n) (<= (<< (+ n 2) 19) (load8 b 0)))   ; n is below its room: one look at the header

;; Copies all that ROOTS, the objects that stay and the stack from STACK on lead to, one behind the other from TO on. Gives the end.
(closed (survivors to stack)
  (do
    (store8 HEAP 48 to)
    (updated-range ROOTS (+ ROOTS (root-bytes)))
    (updated-range stack (vals))
    (updated-range CELL-VALUES (nth CELL-VALUES (load8 CELL-COUNT 0)))
    (let (p (load8 HEAP 72)) (updated p (+ HEAP 80)))
    (let (end (updated to (+ HEAP 48))) (if (load8 THREADS 0) (threads-moved end) end))))
;; Update words up to Q, then scan the objects up to the limit pointed to by END. Copying may advance that limit.
;; Lists carry T-MANY on roots/stacks; inside the heap only a table's layout word (offset 8) carries OUT = T-MANY, and the main function
;; of a finished program may keep a list that was made ahead.
(rare (update-many at w) (store8 at 0 (| (<< T-MANY TAG) (carried (& w LOW-48)))))
(def (update-plain at from size)
  (let (w (load8 at 0))
    (if (u< (- w from) size) (store8 at 0 (carried w)))))
(def (update-word at from from-many size)
  (let (w (load8 at 0))
    (if (u< (- w from) size) (store8 at 0 (carried w))
      (u< (- w from-many) size) (update-many at w))))
(closed (updated-range at q)
  (let (from (load8 HEAP 16) from-many (+ from (<< T-MANY TAG)) size (load8 HEAP 24))
    (rec go (at at)
      (if (< at q) (do (update-word at from from-many size) (go (+ at 8)))))))
(closed (updated q end)
  (let (from (load8 HEAP 16) from-many (+ from (<< T-MANY TAG)) size (load8 HEAP 24))
    (rec go (at q end-of q q q)
      (if (<= (+ at 32) end-of)
        (do (update-plain at from size) (update-plain (+ at 8) from size) (update-plain (+ at 16) from size) (update-plain (+ at 24) from size) (go (+ at 32) end-of q))
        (do
          (if (<= (+ at 16) end-of)
            (do (update-plain at from size) (update-plain (+ at 8) from size)
                (if (< (+ at 16) end-of) (update-plain (+ at 16) from size)))
            (< at end-of)
            (update-plain at from size))
          (if (< q (load8 end 0))
            (let (h (load8 q 0) next (+ q (& (>> h 16) 0xffffffff)) first (& (>> h 8) 255))
              (if (= (& h 255) K-TABLE)
                  (if (& first COMPACT) (go (+ q 8) (- next (* 8 (- first COMPACT))) next)
                    (do (update-word (+ q 8) from from-many size)
                        (go (+ q 16) (if (< first NUMBERS) next (- next (* 8 (- first NUMBERS)))) next)))
                (= first PLAIN) (go next next next)
                (= (& h 255) K-LISTED) (do (updated-range (+ q 16) next) (go next next next))
                (< first NUMBERS) (go (+ q (* 8 first)) next next)
                (go (+ q 8) (- next (* 8 (- first NUMBERS))) next)))
            q))))))
;; COROUTINES (lua/threads.qc). All their blocks, the one that is running, those that nobody needs any more, and how many are in use.
(room THREADS 8) (room THREAD 8) (room FREE-THREADS 8) (room THREAD-COUNT 8)
;; A block: the next one, the catch to go on from, the end and the start of its values, who resumed it or the next free one, its state, whether this collection
;; has seen it, and three values: its object, what is to be closed, its function. Its stack of values begins behind them.
(def T-NEXT 0) (def T-RECORD 8) (def T-TOP 16) (def T-BOTTOM 24) (def T-RESUMER 32) (def T-STATE 40) (def T-SEEN 48) (def T-OBJECT 56) (def T-OPEN 64) (def T-FUNCTION 72)
(def THREAD-VALUES 96)
(def SUSPENDED 1) (def RUNNING 2) (def NORMAL 3)
(def THREAD-WORTH 8192)   ; bytes that a small one takes
(def (block-free b)
  (do (store8 b T-STATE 0) (store8 THREAD-COUNT 0 (- (load8 THREAD-COUNT 0) 1)) (store8 b T-RESUMER (load8 FREE-THREADS 0)) (store8 FREE-THREADS 0 b)))
;; One that waits is needed as long as somebody has its object: what lies on its stack may lead to the next. Objects are scanned up to END.
(closed (threads-moved end)
  (rec go (c (load8 THREADS 0) more 0 end end)
    (if c
      (let (state (load8 c T-STATE))
        (if (or (= state 0) (load8 c T-SEEN) (and (= state SUSPENDED) (& (load8 (load8 c T-OBJECT) 0) 1))) (go (load8 c T-NEXT) more end)
          (do
            (store8 c T-SEEN 1) (updated-range (+ c T-OBJECT) (+ c T-FUNCTION 8))
            (if (!= c (load8 THREAD 0)) (updated-range (load8 c T-BOTTOM) (load8 c T-TOP)))
            (go (load8 c T-NEXT) 1 end))))
      more (go (load8 THREADS 0) 0 (updated end (+ HEAP 48)))
      (do (threads-swept) end))))
(def (threads-swept)
  (rec go (c (load8 THREADS 0))
    (if c (do (if (load8 c T-SEEN) (store8 c T-SEEN 0) (load8 c T-STATE) (block-free c)) (go (load8 c T-NEXT))))))
;; Allow twice the live set plus up to one initial allocation, always covering the pending request. The stack is read each time, so it counts as live.
;; Only next to nothing alive gets along with the small halves: with a quarter of one, each collection would come after too little work.
(def (budget-after live want)
  (let (all (+ live (* THREAD-WORTH (load8 THREAD-COUNT 0)))
        need (max (+ live want) (+ (<< all 1) (min all INITIAL))))
    (if (< need (>> HALF-SPACE 2)) FIRST-BUDGET (pages (max need INITIAL)))))
(closed (collect want)
  (only-at-run)
  (let (at (load8 HEAP 40) size (>> (load8 HEAP 24) 1) new (+ at size) old (load8 HEAP 56) made (- (load8 HEAP 0) (load8 HEAP 96)) used (+ made (- (load8 HEAP 64) old))
        needs (+ used want SPARE) more (> needs size)
        size-then (if more (& (+ needs needs 0xfffff) (- 0 0x100000)) size) at-then (if more (map-room (* 3 size-then)) at)
        paired (and (< old new) (< (- (load8 HEAP 0) old) HALF-SPACE))
        to (if (or more (>= old new)) at-then paired (if (= old at) (+ at HALF-SPACE) at) (+ new size)))
    (do
      ;; For a copy within the first page, only the occupied half can contain source pointers.
      (if paired (moving-objects old (load8 HEAP 0)))
      (let (end (survivors to (load8 HEAP 32)) live (- end to)
            ;; Reuse whole pages just filled in this allocation space. A new mapping starts fresh.
            budget (max (budget-after (+ live (- (vals) (load8 HEAP 32))) want) (if more 0 (& made (- 0 PAGE)))))
        (do
          (if more (sys 11 at (* 3 size)))
          (store8 HELD-FROM 0 0)
          (if (>= budget (<< 1 21)) (large-pages at-then (* 3 size-then)))
          (spaces! at-then size-then to end budget))))))
;; Forward what lies in a table through its table. A forwarding address is even.
(rare (carried-within p h)
  (let (at (<< (& (>> h 8) 255) 3) g (load8 (- p at) 0)) (+ at (if (& g 1) (carried-off (- p at) g) g))))
(def (carried p)
  (let (h (load8 p 0))
    (if (= (& h 1) 0) h
      (lies-in-table? h) (carried-within p h)
      (carried-off p h))))
(closed (carried-off p h)
  (let (to (load8 HEAP 48) n (& (>> h 16) 0xffffffff))
    (store8 HEAP 48 (+ to n))
    (let (w1 (load8 p 8)) (store8 to 0 h) (store8 to 8 w1))
    (if (> n 32)
      (if (<= n 64)
        (if (> n 48)
          (if (= n 64) (let (a (load8 p 16) b (load8 p 24) c (load8 p 32) d (load8 p 40) e (load8 p 48) f (load8 p 56))
                         (store8 to 16 a) (store8 to 24 b) (store8 to 32 c) (store8 to 40 d) (store8 to 48 e) (store8 to 56 f))
            (let (a (load8 p 16) b (load8 p 24) c (load8 p 32) d (load8 p 40) e (load8 p 48))
              (store8 to 16 a) (store8 to 24 b) (store8 to 32 c) (store8 to 40 d) (store8 to 48 e)))
          (if (= n 48) (let (a (load8 p 16) b (load8 p 24) c (load8 p 32) d (load8 p 40))
                         (store8 to 16 a) (store8 to 24 b) (store8 to 32 c) (store8 to 40 d))
            (let (a (load8 p 16) b (load8 p 24) c (load8 p 32))
              (store8 to 16 a) (store8 to 24 b) (store8 to 32 c))))
        (let (a (load8 p 16) b (load8 p 24))
          (store8 to 16 a) (store8 to 24 b)
          (copy8-wide (+ to 32) (+ p 32) (>> (- n 32) 3))))
      (if (> n 24)
        (let (a (load8 p 16) b (load8 p 24)) (store8 to 16 a) (store8 to 24 b))
        (> n 16)
        (store8 to 16 (load8 p 16))))
    (store8 p 0 to)
    to))
