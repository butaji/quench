;; HEAP: Lua's words, objects, and the collector that copies all that is alive.
;;
;; A word: 0 is nil. The upper 16 bits are the tag: 0 an address, 1..0xfff9 a float (its bits + 2^48), and the ones below.
;; An object: header, then words. Header = kind (odd) + first * 2^8 + bytes * 2^16 + class * 2^48; from word `first` on all words are values, those before are
;; plain; first = PLAIN: all are plain; first = NUMBERS + n: values from word 1 on, and the last n words are plain. So the collector needs no kinds. A header of a moved object is its new address, which is even.
(use "qx/blocks.qc")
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
;; The highest word without a tag names no object. So what may be undefined, null or an object lies in one range, and either end can be left out.
(def JS-NULL (val LOW-48))
(def (js-nullish? (v val)) (and (u< (int v) ONE-TAG) (not (object-word? v))))   ; of what may be an object too only the ends are asked for
;; A whole number of up to 48 bits is its word but for HALF, so words are added and compared as they are. They are the highest words of all.
(def (small? (v val)) (not (u< (int v) AT-HAND)))
(def (int-word n) val (val (- n HALF)))
(def (int48 (v val)) (+ (int v) HALF))
(def (address (v val)) (pointer (& (int v) LOW-48)))

(def K-STR 1)
(def K-VALS 3)
(def K-BYTES 5)
(def OPAQUE-CLASS 1)  ; class field reserved for the retired open-image snapshot/gap K-BYTES marker
(def K-TABLE 7)
(def K-LAYOUT 9)
(def K-FN 11)
(def K-LISTED 19)   ; one that gets its arguments as one list
(def (is-function s) (if (< s 0) 0 (or (= (& s 255) K-FN) (= (& s 255) K-LISTED))))
(def K-ARRAY 15)
(def K-SLOTS 21)   ; the slots of a table that has outgrown those it was made with
(def K-THREAD 23)
(def K-MADE 25)     ; a struct, an array or an exception of WebAssembly (wasm/objects.qc)
(def K-BIG 27)      ; a whole number of any size (js/bigint.qc)
(def PART 64)
(def K-WITHIN (+ K-ARRAY PART))   ; a list that was made with its table and lies in it, behind the slots
;; What lies in a table has in place of `first` how many words it is from the table's start.
(def (lies-in-table? h) (& h PART))
;; Of 1 to 2^48 - 2 only the sum with AT-HAND + 1 is above it.
(def (object-word? (v val)) (u< (+ AT-HAND 1) (+ (int v) (+ AT-HAND 1))))
(def (raw-kind (v val)) (if (object-word? v) (load1 v 0) 0))
(def (function-object? (v val)) (is-function (raw-kind v)))
(def (closure-kind n) (if (& (fn-notes (fn n)) LISTED) K-LISTED K-FN))
;; Query IDs for `facts-say` (answered by `heard` in lua/facts.qc).
(def F-PLACE 0)
(def F-META 1)
(def F-PLAIN 2)
(def F-NAME 3)
(def F-HAS-INDEX 4)
(def F-HIDES 118)     ; may an object that has V as `undefined` hide what it inherits? 0: nobody writes that
(def F-STR-METHOD 5)
(def F-META-METHOD 6)
(def F-EQ-OR-META 8)
(def F-SLOTS-AT 10)
(def F-VERSION 14)
(def F-LIST-AT 18)
(def F-WALKS 16)
(def F-SLOT-TYPE 20)
(def F-INSIDE 22)
(def F-ROUND 36)
(def F-CALLEE 24)
(def F-BEHIND 30) (def F-BEHELD 32)
(def F-USUAL 28)
(def F-ALIAS 42)
(def F-FITS 44)
(def F-NUMBERED 52) (def F-ENDS-WITH 54) (def F-NEAR-END 56)
(def F-TURN 46)
(def F-UNWRITTEN 48)
(def F-BOOL 50)
(def F-SHARED 64)
(def F-SETTLED 62)    ; v is the layout of a constructor: what tables share says the same from when it is made on
(def F-FRACTION 66)    ; is one of the two a fraction, as far as anybody can see?
(def F-ONE-FORM 70)    ; are all numbers under key v of base kept as fractions?
(def F-CLASSED 72)     ; 0 when nobody asks for classes, as in a finished program
(def F-ALL-KINDS 76)   ; has the place where V is remembered met as many kinds as it is made for? Asked when code is made: asked by the code it would end what a way that leaves proves
(def F-OUTSIDE 78)
(def F-NO-NEWINDEX 80)
(def F-NO-SUB 82)
(def F-BIG 90)         ; 0: the program names no numbers of any size
(def F-NO-OBJECT 88)   ; is v surely no object: a number, a text, true, false or nothing?
(def F-CALLED 94)      ; v is the function numbered BASE: here it is that one that is called
(def F-FLOAT-OR-NIL 97) ; is v known to be num-val or nil (0)?
(def F-NIL-COUNTED 99) ; may a fraction come from counting with nil (0) as if it were one? Only where F-FLOAT-OR-NIL is answered.
(def F-PART 74)        ; was v just made by str-part(s, from, m)?
(def F-EXACT 68)       ; is v a float made directly from a small integer?
(def F-ASKED 96)       ; may a finalizer be due? V unless code is made for a program that names none
(def F-GIVES 58) (def F-ONE 60)     ; v is what function BASE gives; is v one value, no list of them?
(def F-WORD 86)      ; 1: v is a whole number in a word, or nil; 2: surely a whole number
(def F-LONG 112)     ; may both, v and base, be whole numbers of more than 52 bits, which nothing but a finished program keeps as such?
(def F-VIEW 110)     ; the kind of the typed array whose list is BASE, as an example shows it (js/typed.qc): what it says has to be asked
(def F-DENSE 84)     ; a push-only dense JS array whose length equals its list count and whose slots stay inside
;; A number cannot be a string or list, but it can be a boxed integer.
(def (number-or-plain? (v val)) (= (facts-say F-PLAIN v v) 1))
;; Of two such only the same words are equal. Of two whole numbers `ints?` says more, but takes them apart: JS compares those that stand in fields.
(def (words-or-nil? (a val) (b val)) (let (x (facts-say F-WORD a a) y (facts-say F-WORD b b)) (and (> x 0) (> y 0) (< (+ x y) (+ 4 JS)))))
(def (kind-of (v val)) (if (number-or-plain? v) 0 (raw-kind v)))
(def (boxed? (v val)) (if (number-or-plain? v) (object-word? v) (= (raw-kind v) K-INT)))
(def (header-size h) (& (>> h 16) 0xffffffff))
(def (size-of (v val)) (load4 v 2))
(def PLAIN 255)
(def NUMBERS 128)   ; + 0 on a table: only layout and list pointers precede its plain elements
(def COMPACT 64)   ; + n: a table with one word in front of its values (rt/table.qc), and the last n words are plain
(def (header kind first bytes) (| kind (<< first 8) (<< bytes 16)))

;; Collection copies survivors between the two outer spaces; a large heap slides together instead (rt/slide.qc). Allocate behind them when
;; everything fits in INITIAL. Larger rounds reuse the middle space for new objects.
;; Free, limit, start and size of the two source spaces, stack bottom, start of all three spaces (0 once the empty one is released),
;; next free while copying, bounds of old objects, bounds of the objects the finished program starts with, start of new objects.
(given HEAP 104)
;; Words outside that another language keeps (wasm/objects.qc): who lists them, 0 if nobody does; then from where to where the list goes, each item a range.
(given MORE-ROOTS 24)
(def (roots-asked) (if (load8 MORE-ROOTS 0) (call (load8 MORE-ROOTS 0))))
;; Above FIRST-BUDGET, ordinary windows already cover INITIAL. An exact reclaimed
;; batch is at least four fifths of MADE, which exceeds HEADROOM.
(room COLLECTIONS 8)
(def (next-window budget)
  (if (<= WINDOW INITIAL) budget
    (let (n (load8 COLLECTIONS 0)) (store8 COLLECTIONS 0 (+ n 1)) (window-of budget n (if (load8 (fn 1) 40) (>> WINDOW 1) (max WINDOW (min HEADROOM (<< budget 2))))))))
;; ROUNDS of loops give back what they made (lua/rounds.qc): objects from the address HELD-FROM on, but not those from further up, are held by nobody older.
(given HELD-FROM 8)
(def NOTHING-HELD (- (<< 1 47) 1))
(def (has-rounds?) (!= (facts-say F-ROUND (val B-ROUND) (val 0)) 0))
(def (kept-from (t val))
  (if (has-rounds?)
    (let (new (load8 HEAP 96))
      (store8 HELD-FROM 0 (min (load8 HELD-FROM 0) (if (u< (- (int t) new) (- (load8 HEAP 0) new)) (int t) 0))))
    0))
;; A text never changes, so the same two parts joined again give the text made before (rt/str.qc). For the last few: both parts and what they gave.
;; It says where they lie, so it is empty after a collection. A program whose rounds give back what they made has none: there nothing is ever left to try.
(def JOIN-BITS 3)
(def MOST-JOINS (<< 1 JOIN-BITS))
(room TEXTS-JOINED (* 24 MOST-JOINS))
;; Looking has to pay: so many joins in a row may be new ones, then nobody looks until the next collection.
(def JOINS-TRIED 64)
(room JOINS-LEFT 8)
(def (joins-forgotten) (if (not (block-on B-ROUND)) (do (store8 JOINS-LEFT 0 JOINS-TRIED) (clear-bytes TEXTS-JOINED (* 24 MOST-JOINS)))))
;; A REGION of its own has the objects that are dead when the round that makes them ends, though others of the same round stay (lua/rounds.qc). It shares the middle
;; space with new objects, and a collection in the middle of a round empties it: what is alive then goes on in the heap.
;; Free, limit, how far from its start the open round began, start, how much has found no room, how much it may take.
(given REGION 48)
(def (region?) (block-on B-REGION))   ; only a finished program has one
(def REGIONAL (<< 1 20))     ; in the number of a round that has some,
(def IN-REGION (<< 1 40))    ; and in what a constructor knows of its table (lua-table)
;; words outside the heap that hold values: the runtime's own, then the constants of each function
(def ROOT-CAPACITY 4096)
(given ROOTS ROOT-CAPACITY)
(def ROOT-SIZE (+ HEAP 88))   ; only the fixed roots and those made by specialization
(def (root-bytes) (load8 ROOT-SIZE 0))
;; What methods of classes are (rt/class.qc).
(def MOST-CELLS 512)
(given CELL-COUNT 8)
;; Cell numbers start at one. Separate arrays let QX pack them with small globals.
(def CELL-INDEX-BYTES (* 4 MOST-CELLS))
(room CELL-VALUES (* 8 MOST-CELLS))
(room CELL-KEYS (* 8 MOST-CELLS))
(room CELL-INDEX CELL-INDEX-BYTES)
(def (class-cell n) (+ CELL-VALUES (<< n 3) -8))
(def (map-failed? p) (u< (- -4096 1) p))
(def MAP-ANON-NORESERVE 0x4022)
(def (map-room bytes) (let (p (sys 9 0 bytes 3 MAP-ANON-NORESERVE -1 0)) (if (map-failed? p) (int (memory-ended)) p)))
;; Where nobody would catch it, as when the last words are said, the program ends.
(rare (memory-ended) val (if (load8 (fn 0) 16) 0 (wrong "not enough memory\n")) (throw (loadv ROOTS R-NO-MEMORY)))
;; Copy from one outer space and the middle. Split the middle only for programs with a region.
(def (space-size) (>> (load8 HEAP 24) 1))
(def SPACES 3)
;; Use the existing arena until growth. Only whole pages of this room may be released.
(given FIRST-HEAP (+ (* SPACES SPACE-SIZE) PAGE))
(def (new-room size) (>> size (region?)))
(def (moving-objects from end) (store8 HEAP 16 from) (store8 HEAP 24 (- end from)))
(def (spaces! at size old end bytes stays)
  (let (middle (+ at size) small (<= bytes INITIAL) new (if (or small stays) end middle) limit (if small (+ old bytes) stays (min (+ end bytes) (+ old (- size SPARE))) (+ new (min bytes (- (new-room size) SPARE)))))
    (store8 HEAP 0 new) (store8 HEAP 96 new) (store8 HEAP 8 limit) (store8 HEAP 16 (if (< old middle) at middle)) (store8 HEAP 24 (* 2 size))
    ;; While allocations fit beside survivors, let temporary objects use the reserved space before spilling into the heap.
    (if (region?) (let (r (+ middle (new-room size))) (do (store8 REGION 0 r) (store8 REGION 24 r) (store8 REGION 16 0) (store8 REGION 8 (+ r (if small SPARE (load8 REGION 40)))))))
    (joins-forgotten)
    (store8 HEAP 40 at) (store8 HEAP 56 old) (store8 HEAP 64 end) 0))

(rare (more-room bytes) (do (collect bytes) (reserve-object bytes)))
(def (reserve-in at bytes)
  (let (p (load8 at 0) q (+ p bytes))
    (if (<= q (load8 at 8)) (do (store8 at 0 q) p) (= at HEAP) (more-room bytes) (region-full bytes))))
(def (reserve-object bytes) (reserve-in HEAP bytes))
;; What finds no room there lies in the heap. A round that ends says how much room it could have used: one that never ends holds only a little.
(rare (region-full bytes) (do (store8 REGION 32 (+ (load8 REGION 32) bytes)) (reserve-object bytes)))
(def (round-size) (- (load8 REGION 0) (load8 REGION 24) (load8 REGION 16)))
(rare (region-grows before)
  (let (n (min (max (load8 REGION 40) (+ (round-size) (- (load8 REGION 32) before))) (new-room (space-size))))
    (store8 REGION 40 n) (store8 REGION 8 (+ (load8 REGION 24) n))))
;; What a table grows into lies where it does, if that is of the open round: what is older outlives it.
(def (of-round? (t val)) (and (region?) (< (int t) (load8 REGION 0)) (>= (- (int t) (load8 REGION 24)) (load8 REGION 16))))
(def (grows-in (t val)) (if (of-round? t) REGION HEAP))
;; A new array's capacity answers the first bounds checks. Keep that store
;; on the value. Initialize other headers through the raw address.
;; The constructor writes the prefix. Only the remaining words need zeroing.
(born (allocate-as kind h bytes prefix) val (allocate-in kind HEAP h bytes prefix bytes))
;; Unboxed fields written at birth can follow the cleared interval.
(born (allocate-in kind at h bytes prefix end) val
  (let (p (reserve-in at bytes))
    (if (= kind K-ARRAY)
      (let (o (val p)) (do (store8 o 0 h) (if (> end prefix) (clear-bytes (+ (int o) prefix) (- end prefix))) o))
      (do (store8 p 0 h) (let (o (val p)) (do (if (> end prefix) (clear-bytes (+ (int o) prefix) (- end prefix))) o))))))
(born (allocate kind first bytes prefix) val (allocate-as kind (header kind first bytes) bytes prefix))
(born (allocate-wide kind at first bytes prefix) val
  (let (o (val (reserve-in at bytes)))
    (store8 o 0 (val (header kind first bytes)))   ; as a value: no word that says what slots are
    (if (> bytes prefix) (clear-wide (+ (int o) prefix) (- bytes prefix))) o))
(born (object kind first bytes) val (allocate kind first bytes 8))
(born (object-in kind at first bytes) val (allocate-in kind at (header kind first bytes) bytes 8 bytes))
(def (room-for kind first bytes own) val (if own (object kind first bytes) (let (p (take bytes)) (do (store8 p 0 (header kind first bytes)) (val p)))))
(def (allocation-end) (+ (load8 HEAP 96) (- (new-room (space-size)) INITIAL)))
;; An in-place extension leaves no garbage. In the middle space allow the
;; largest growing block plus the usual headroom, so the next small allocation
;; need not copy that block. Adding each extension to the limit would let dead lists pile up.
(closed (grow-object (b val) had more)
  (let (end (+ (int b) had) new (load8 HEAP 96))
    (if (and (= end (load8 HEAP 0)) (> end new))
      (let (limit (load8 HEAP 8) together (= new (load8 HEAP 64)) room (if together limit (- (allocation-end) SPARE)))
        (if (<= (+ end more) room)
          (do (if (and (not together) (> had HEADROOM)) (store8 HEAP 8 (max limit (min room (+ new had more HEADROOM)))))
              (longer HEAP b end more)) 0))
      (and (= end (load8 REGION 0)) (of-round? b) (<= (+ end more) (load8 REGION 8))) (longer REGION b end more)
      0)))
(def (longer at (b val) end more) (do (store8 at 0 (+ end more)) (clear-wide end more) (store8 b 0 (+ (load8 b 0) (<< more 16))) 1))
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
    (updated-range stack (vals)) (left-over (load8 THREAD 0) (vals))
    (updated-range CELL-VALUES (nth CELL-VALUES (load8 CELL-COUNT 0)))
    (rec go (r (load8 MORE-ROOTS 8)) (if (< r (load8 MORE-ROOTS 16)) (do (updated-range (load8 r 0) (load8 r 8)) (go (+ r 16)))))
    (let (p (load8 HEAP 72)) (updated p (+ HEAP 80)))
    (let (end (updated to (+ HEAP 48))) (if (and (block-on B-THREADS) (load8 THREADS 0)) (threads-moved end) (afar-moved end)))))
;; Update words up to Q, then scan the objects up to the limit pointed to by END. Copying may advance that limit.
;; Lists carry T-MANY on roots/stacks; inside the heap only a table's layout word (offset 8) carries OUT = T-MANY, and the main function
;; of a finished program may keep a list that was made ahead.
(def (update-plain at from size)
  (let (w (load8 at 0))
    (if (u< (- w from) size) (store8 at 0 (carried w)))))
(def (update-word at from size)
  (let (w (load8 at 0) p (& w LOW-48) tag (>> w TAG))
    (if (and (u< (- p from) size) (or (= tag 0) (= tag T-MANY)))
      (store8 at 0 (| (<< tag TAG) (int (carried (pointer p))))))))
(closed (updated-range at q)
  (let (from (load8 HEAP 16) size (load8 HEAP 24))
    (rec go (at at)
      (if (< at q) (do (update-word at from size) (go (+ at 8)))))))
;; A list at FIRST-SLOT leaves just one value before its header and count.
;; Only the old owner's forwarding address proves the list belongs to this copy.
(def (within-here q from size)
  (let (p (load8 q 16))
    (and (u< (- p from) size) (= (load2 p 0) (header K-WITHIN (/ FIRST-SLOT 8) 0)) (= (load8 (- p FIRST-SLOT) 0) q))))
;; Objects that hold no values, as texts, often lie side by side: what comes behind those from Q on.
(def (behind-plain q end)
  (rec go (q q) (let (h (if (< q (load8 end 0)) (load8 q 0) 0)) (if (= (& h 0xff00) (<< PLAIN 8)) (go (+ q (header-size h))) q))))
;; One loop for objects and words: so an object's kind is asked once for both ends of its values. A loop within a loop was 3 % slower on x86-64 (aot CD, Havlak).
(closed (updated q end)
  (let (from (load8 HEAP 16) size (load8 HEAP 24))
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
            (let (h (load8 q 0) next (+ q (header-size h)) first (& (>> h 8) 255))
              (if (= (& h 255) K-TABLE)
                  (if (and (block-on B-COMPACT) (& first COMPACT))
                    (if (block-on B-SCAN-COMPACT)
                      (go (+ q 8) (if (block-on B-SUFFIX) (- next (* 8 (- first COMPACT))) next) next)
                      (go next next next))
                    (do (let (w (load8 q 8) p (pointer (& w LOW-48))) (if (u< (- p from) size) (store8 q 8 (| (& w (^ LOW-48 -1)) (int (carried p))))))
                        (if (and (block-on B-WITHIN) (within-here q from size))
                          (do (store8 q 16 (+ q FIRST-SLOT)) (update-plain (+ q 24) from size) (go (+ q FIRST-SLOT 16) next next))
                          (go (+ q 16) (if (and (block-on B-PLAIN-LIST) (= first NUMBERS)) (+ q 24)
                                          (and (block-on B-NUMBERS) (> first NUMBERS)) (- next (* 8 (- first NUMBERS))) next) next))))
                (< first NUMBERS)
                  (if (and (block-on B-SAVED-LIST) (= (& h 255) K-LISTED))
                      (do (rec each (at (+ q 16)) (if (< at next) (do (update-word at from size) (each (+ at 8)))))
                          (go next next next))
                      (go (+ q (* 8 first)) next next))
                (= first PLAIN) (let (next (behind-plain next end)) (go next next next))
                (go (+ q 8) (- next (* 8 (- first NUMBERS))) next)))
            q))))))
;; COROUTINES (lua/threads.qc). All their blocks, the one that is running, those that nobody needs any more, and how many are in use.
(given THREADS 8) (given THREAD 8) (given FREE-THREADS 8) (given THREAD-COUNT 8)
;; A block: the next one, the catch to go on from, the end and the start of its values, who resumed it or the next free one, its state, whether this collection
;; has seen it, and three values: its object, what is to be closed, its function; then whether it has run since the last collection, and the catch around its function. Its stack of values begins behind them.
(def T-NEXT 0) (def T-RECORD 8) (def T-TOP 16) (def T-BOTTOM 24) (def T-RESUMER 32) (def T-STATE 40) (def T-SEEN 48) (def T-OBJECT 56) (def T-OPEN 64) (def T-FUNCTION 72) (def T-RAN 80) (def T-ENTRY 88)
(def THREAD-VALUES 96)
(def THREAD-BYTES (<< 1 24))   ; of each stack
(given MAIN-THREAD THREAD-VALUES)
(def SUSPENDED 1) (def RUNNING 2) (def NORMAL 3) (def FAILED 4)
(def (block-free b)
  (do (store8 b T-STATE 0) (store8 THREAD-COUNT 0 (- (load8 THREAD-COUNT 0) 1)) (store8 b T-RESUMER (load8 FREE-THREADS 0)) (store8 FREE-THREADS 0 b)))
;; One that waits is needed as long as somebody has its object: what lies on its stack may lead to the next. Objects are scanned up to END.
(closed (threads-moved end)
  (rec go (c (load8 THREADS 0) more 0 end end)
    (if c
      (let (state (load8 c T-STATE))
        (if (or (= state 0) (load8 c T-SEEN) (and (or (= state SUSPENDED) (= state FAILED)) (& (load8 (load8 c T-OBJECT) 0) 1))) (go (load8 c T-NEXT) more end)
          (do
            (store8 c T-SEEN 1) (updated-range (+ c T-OBJECT) (+ c T-FUNCTION 8))
            (if (!= c (load8 THREAD 0)) (updated-range (load8 c T-BOTTOM) (load8 c T-TOP)))
            (go (load8 c T-NEXT) 1 end))))
      more (go (load8 THREADS 0) 0 (updated end (+ HEAP 48)))
      (let (far (afar-moved end)) (if (!= far end) (go (load8 THREADS 0) 0 far) (do (threads-swept) end))))))
;; What belongs to a compact table that is alive is alive (rt/table.qc, AFAR): until nobody new turns up. Then those whose table has died go.
(rare (afar-moved end) (if (any-afar?) (afar-carried end) end))
(rare (afar-carried end)
  (let (from (load8 HEAP 16) size (load8 HEAP 24) n (load8 AFAR 8))
    (rec go (i 0 end end)
      (if (< i n)
        (let (p (afar-pair i) t (load8 p 0) moves (u< (- t from) size))
          (if (and moves (& (load8 (pointer t) 0) 1)) (go (+ i 1) end)
            (do (if moves (store8 p 0 (load8 (pointer t) 0)))
                (update-plain (+ p 8) from size) (go (+ i 1) end))))
        (let (far (updated end (+ HEAP 48))) (if (!= far end) (go 0 far) (do (afar-left from size 0) end)))))))
(rare (afar-left from size marked)
  (let (n (load8 AFAR 8))
    (rec go (i 0 j 0)
      (if (= i n) (do (store8 AFAR 8 j) (afar-indexed))
        (let (p (afar-pair i) off (- (load8 p 0) from))
          (if (and (u< off size) (not (and marked (alive? off)))) (go (+ i 1) j)
            (do (copy8 (afar-pair j) p 2) (go (+ i 1) (+ j 1)))))))))
(def (threads-swept)
  (rec go (c (load8 THREADS 0))
    (if c (do (if (load8 c T-SEEN) (store8 c T-SEEN 0) (load8 c T-STATE) (block-free c))
              (if (and (load8 c T-RAN) (!= c (load8 THREAD 0))) (do (store8 c T-RAN 0) (left-over c (load8 c (if (load8 c T-STATE) T-TOP T-BOTTOM)))))
              (go (load8 c T-NEXT))))))
(def (any-four p) (| (| (load8 p 0) (load8 p 8)) (| (load8 p 16) (load8 p 24))))
;; What frames that are done have left above the TOP of the values of block C (0: there is only one) would become a register of the next frame and lead to nothing:
;; it goes. A frame begins with its function and has at most MOST-LEFT words that may be nil, so behind eight times as many without a value there is none.
(def MOST-LEFT 128)
(closed (left-over c top)
  (let (end (if (and c (!= c MAIN-THREAD)) (+ c THREAD-BYTES -2048) (+ (& top (- 0 (<< 1 30))) VALUES-BYTES)))
    (rec go (at top none 0)
      (if (or (= top 0) (= none (* 8 MOST-LEFT)) (>= at end)) 0   ; no top: qx reads this and has no such stack
        ;; Skip only whole empty groups. Advance one word through a mixed group or the stack tail.
        (and (<= (+ at 64) end) (= (| (any-four at) (any-four (+ at 32))) 0)) (go (+ at 64) (+ none 8))
        (do (store8 at 0 0) (go (+ at 8) 0))))))
;; What 512 places that call went to, 32 bytes each (lua/rules.qc).
(def CALL-SITES 512)
(given SOON (* CALL-SITES 32))
(given SOON-NOTED 8)   ; byte offset plus one of the last site touched since collection
;; Only the two source spaces and a page for the last four-word copy must stay mapped.
;; Linux MADV_DONTNEED (4) drops anonymous pages from RSS; Darwin requires MADV_FREE_REUSABLE (7).
(def (madv-drop) (if HOST-MAC 7 4))
(def (emptied from end) (let (p (pages from)) (if (> end p) (sys 28 p (& (- end p) (- 0 PAGE)) (madv-drop)) 0)))
(def (release-destination at size source)
  (sys 11 (if (= source at) (+ at (* 2 size) PAGE) at) (- size PAGE)))
(use "rt/slide.qc")
;; How far a sliding heap has ever reached. Its pages are there already: to fill them again costs no memory, and a collection less.
(room REACHED 8)
(def (had-before used slides) (let (most (if slides (max used (load8 REACHED 0)) 0)) (do (store8 REACHED 0 most) most)))
(def (can-slide?) (not (or (region?) (and (block-on B-THREADS) (load8 THREADS 0)))))
;; What only reads programs lies apart, beside what only compiles them (qx/reach.qc). Its pages are as the file has them, so the system may have them back:
;; at the first collection, as a run that has none is over soon. Image writers without such a part leave its place and size 0, and a finished program has no usual run.
(rare (code-away) (let (far (load8 (fn 1) 48) usual (load4 (fn 1) 60)) (sys 28 (- far usual) (+ usual (load4 (fn 1) 56)) 4)))
;; Beside a small heap the compiler's own pages are much, so they go as soon as it is done. Beside a large one reading them again costs more than they take.
;; There they go at the next collection, once.
(room PAGES-WENT 8)
(rare (compiler-away) (if (<= (- (load8 HEAP 8) (load8 HEAP 96)) WHOLE-FROM) (its-pages-away) (store8 PAGES-WENT 0 0)))
(def (its-pages-away) (sys 28 (load8 (fn 1) 48) (load4 (fn 1) 56) 4))
;; What compiles needs much for itself. Where the last collection copied a large heap from, and where the next one copies it to, nothing stands: that goes back first.
(rare (rest-away)
  (let (at (load8 HEAP 40) end (load8 HEAP 8) made (load8 HEAP 96))
    (if (and at (> (- end made) WHOLE-FROM))
      (do (emptied at (min made (load8 HEAP 56))) (emptied (max (load8 HEAP 0) (max end (load8 HEAP 64))) (+ at (* SPACES (space-size)))))
      ;; Beside a small heap the code of the run goes as well, the steps of the interpreter above all: what compiles needs little of it.
      (<= (- end made) WHOLE-FROM) (let (usual (load4 (fn 1) 60)) (sys 28 (- (load8 (fn 1) 48) usual) usual 4)))))
;; What the parser, mix and the printer wrote for themselves (core/write.qc, TURNS) is read by nobody once they are done. Beside a large heap it goes back then,
;; though not for each of many compiles in a row: to fetch it again after each of 134 cost DeltaBlue 1,400 page faults. (A collection can come while something is read.)
(def (turn-away from size) (sys 28 from size (madv-drop)))
(rare (turns-away)
  (let (own (& (+ OWN (load8 OWN-AT 0) PAGE -1) (- 0 PAGE)))
    (do (turn-away own (- (+ OWN WORK-SIZE) own)) (turn-away TURNS-2 (+ ARG-BYTES (<< 1 28))) (turn-away TURNS-3 (<< 1 27)))))
;; Linux reads what lies up to 64 KB around a page that is read too, but no further than a mapping goes, and a run needs little of each place. So every second part of
;; BY bytes stays out of a core dump: then each is a mapping of its own. Small pieces save memory where accesses are sparse, but each split costs a call.
;; Where pages can be asked for alone (`pages-alone`, on/linux.qc), three calls do for the whole image: half a millisecond of each run that compiles nothing.
;; The library lies beside the compiler: in one piece each function of it that a run uses would bring 64 KB.
;; The second record says where an open program's rows and the apart code lie, and how long that and the code of a usual run before it are (qx/image.qc).
(def (mapped-by from end by) (rec go (p (pointer (& from (- 0 by)))) (if (< p end) (do (sys 28 p by 16) (go (+ p (* 2 by)))))))
(def WHOLE-FROM (<< 1 18))   ; a heap of so much is used up whole: then the system may give it in large pieces
;; Only split the ends needed to start. Allow two read-ahead windows for the first records and the library beside the steps.
;; The reader comes first in the apart code: allow as much for it as for a usual run, clamped to the segment.
;; Keep the original end of the records for the first compilation. More functions may have been read by then.
(def (record-cut end) (min end (+ (fn FIRST-OWN) (* 2 AROUND))))
(def (reader-cut far) (min (load8 (fn 1) 16) (+ far (load4 (fn 1) 60))))
(def (library-cut far) (max (reader-cut far) (- (load8 (fn 1) 16) (* 2 AROUND))))
(room RECORDS-END 8)
(rare (all-parted compiles)
  (let (rows (load8 (fn 1) 40) far (load8 (fn 1) 48) near (- far (load4 (fn 1) 60)) end (fn (made)))
    (if rows
      (do (small-pieces 1)
          (if (not (pages-alone (pages (- (fn FIRST-OWN) PAGE)) (+ far (load4 (fn 1) 56))))
            (do (store8 RECORDS-END 0 end)
                (mapped-by near far (if compiles (* 2 PAGE) PAGE))
                (mapped-by (fn FIRST-OWN) (record-cut end) PAGE)
                (mapped-by far (reader-cut far) (<< 1 14))
                (mapped-by (library-cut far) (load8 (fn 1) 16) PAGE)))))))
;; The rows are parted when the first function gets hot: many runs end before.
(rare (rows-parted)
  (let (rows (load8 (fn 1) 40) far (load8 (fn 1) 48) end (load8 RECORDS-END 0))
    (if rows (do (store8 (fn 1) 40 0)
      (if end (do (mapped-by (record-cut end) end (<< 1 14))
                  (mapped-by (reader-cut far) (library-cut far) (<< 1 14))
                  (mapped-by rows (- far (load4 (fn 1) 60)) PAGE)
                  (mapped-by (load8 (fn 1) 16) (+ far (load4 (fn 1) 56)) PAGE)))))))
;; The next copy but one comes to where this one came from, and a slide leaves as much as died. What stands there beyond the size of what is alive now goes back,
;; if it is much: the rest would only be fetched again.
(rare (outer-away from end) (if (> (- end from) (>> WHOLE-FROM 1)) (emptied from end)))
(moves (collect want)
  (only-at-run)
  (rec go (i (load8 SOON-NOTED 0))
    (if i (let (p (+ SOON (- i 1)) next (- (load4 p 24) 1)) (clear-bytes p 32) (go next))))
  (store8 SOON-NOTED 0 0)
  (roots-asked)
  (if (asks-collector?) (weakened))
  (store8 LARGE 0 0)   ; that walk has counted, too
  (let (at (load8 HEAP 40) size (space-size) new (+ at size) old (load8 HEAP 56) apart (if (region?) (- (load8 REGION 0) (load8 REGION 24)) 0) made (- (load8 HEAP 0) (load8 HEAP 96)) used (+ made (- (load8 HEAP 64) old) apart)
        ;; A region leaves only half of the middle space for the pending allocation.
        ;; A heap stays where it is while no more than half of a space is alive, so that a quarter is free behind it. Whoever asks for a collection by name gets a copy
        ;; without a gap, and a look at where each object went.
        slides (and want at (> used SLIDES-FROM) (= (load8 HEAP 96) (load8 HEAP 64)) (<= want (>> size 2)) (can-slide?))
        needs (<< (+ used want SPARE) (region?)) grow (and (not slides) (> needs size)) more (or grow (not at))
        source (load8 HEAP 16) span (load8 HEAP 24) old-end (load8 HEAP (if (= (load8 HEAP 96) (load8 HEAP 64)) 0 64))
        size-then (if grow (& (+ needs (>> needs 1) (- SPACE-UNIT 1)) (- 0 SPACE-UNIT)) size) at-then (if more (map-room (* SPACES size-then)) at)
        paired (and (not more) (< old new) (<= (+ (- (load8 HEAP 0) old) apart) FIRST-BUDGET))
        to (if slides old (or more (>= old new)) at-then paired (if (= old at) (+ at HALF-SPACE) at) (+ new size)))
    (do
      (if (and (not (load8 COLLECTIONS 0)) (load4 (fn 1) 60)) (code-away))
      (if (and (> used WHOLE-FROM) (not (load8 PAGES-WENT 0))) (do (store8 PAGES-WENT 0 1) (small-pieces 0) (its-pages-away)))
      (if (and grow at) (do (seldom grow) (release-destination at size source)))
      ;; For a copy within the first page, only the occupied half can contain source pointers.
      (if (and paired (= apart 0)) (moving-objects old (load8 HEAP 0)))
      (let (end (if slides (slid old (load8 HEAP 0)) (survivors to (load8 HEAP 32))) live (- end to)
            ;; A rewind hides the batch size. When survivors exceed the remaining
            ;; allocations, only the growth estimate can use the reclaimed bytes.
            stays (and (> live (>> SLIDES-FROM 1)) (<= live (>> size-then 1)) (can-slide?))
            freed (if (and (block-on B-ROUND) (<= live made)) -1 (max 0 (- used live apart)))
            budget (next-window (heap-budget (+ live (- (vals) (load8 HEAP 32))) (if (block-on B-THREADS) (load8 THREAD-COUNT 0) 0) want (if grow 0 made) freed)))
        (do
          (if more (do (seldom more) (sys 11 (if (< old (+ source size)) source (- source PAGE)) (+ span PAGE))))
          (store8 HELD-FROM 0 0)
          ;; The budget includes the live set, and a sliding heap starts new allocations behind it: so count it once. Small objects earn half as much again as they take
          ;; (a slide costs about two copies), large pieces half of what they take; what the heap has reached before is there anyway. Where next to nothing died, small ones earn four times.
          ;; A pending list can exceed the live set. Always leave room for it
          ;; or a second slide will find nothing to reclaim and repeat forever.
          (spaces! at-then size-then to end (if (not (and stays want)) budget (max (- (had-before used slides) live) (max want (max (- (+ live (>> live 1)) (load8 LARGE 0)) (if (< (<< freed 4) made) (<< (- live (load8 LARGE 0)) 2) 0))))) stays)
          ;; From now on the heap stays here: nobody needs the other spaces.
          (if (and stays (not slides)) (do (seldom slides) (emptied at-then to) (emptied (load8 HEAP 8) (+ at-then (* SPACES size-then)))))
          (if (not (or more stays)) (outer-away (+ old live) old-end))
          ;; A full next window will force a new arena. Drop the empty destination now.
          (if (and (not more) (not stays) (> (+ live budget SPARE) (new-room size))
                   (= (release-destination at size (load8 HEAP 16)) 0))
            (store8 HEAP 40 0)))))))
;; Forward what lies in a table through its table. A forwarding address is even.
;; How much of what is alive stands in large pieces. They come and go one by one, and to look over them or to move them is cheap for what they take: so they earn no
;; room for a heap that is being filled, and those from LARGE-FROM on half of it.
(room LARGE 8)
(def LARGE-FROM 2048)
(def (large-seen n) (if (> n LARGE-FROM) (store8 LARGE 0 (+ (load8 LARGE 0) (if (> n WHOLE-FROM) n (>> n 1))))))
(def (carried p)
  (let (h (load8 p 0))
    (if (not (& h 1)) (pointer h)
      (let (n (header-size h))
        (if (and (not (lies-in-table? h)) (<= n 32))
          (let (to (load8 HEAP 48))
            (do (store8 HEAP 48 (+ to n)) (copy-four to p) (store8 p 0 to) to))
          (carried-off p h))))))
(rare (carried-off p h)
  (if (lies-in-table? h)
    (let (at (<< (& (>> h 8) 255) 3)) (+ at (carried (- p at))))
    (copy-object p h)))
;; Whole groups of four words are copied without a look at the size: what is too much lies where the next object comes, or in the room behind the last one.
(def (copy-object p h)
  (let (to (load8 HEAP 48) n (header-size h))
    (large-seen n)
    (store8 HEAP 48 (+ to n))
    (if (and (> n SLIDES-FROM) (or (= (& h 255) K-TABLE) (= (& h 255) K-ARRAY)))
      ;; Only the forwarding word and a possible K-WITHIN header are read again.
      ;; Its offset fits in one byte of words. Keep the prefix, release only whole pages.
      (rec more (i 0)
        (if (< i n)
          (let (j (min n (+ i WHOLE-FROM)))
            (copy8 (+ to i) (+ p i) (>> (- j i) 3))
            (emptied (+ p (max i PAGE)) (+ p j))
            (more j))))
      (do (copy-four to p)
          (rec go (q (+ to 32) r (+ p 32))
            (if (< q (+ to n)) (do (copy-four q r) (go (+ q 32) (+ r 32)))))))
    (store8 p 0 to)
    to))
