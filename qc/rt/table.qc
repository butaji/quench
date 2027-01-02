;; TABLES: a list part and a layout.
;;
;; The list holds the values of the keys 1..count, and the last of them is never nil, so count is a border. Its room behind them may hold values of
;; further keys, as an array of C with gaps does. BEYOND says that a whole number that is none of 1..count may have a value, there or in the layout, and
;; KEYS-AHEAD that one from count + 1 on may: only then has a list that gets longer to look for the next.
;; All other keys stand in the layout, which says at which place of `slots` the value of a key lies. Tables that got the same names of the
;; program as keys in the same order share one layout, so one comparison says where all their fields are. A table with other keys, or with many,
;; has a layout of its own: that is a hash with its keys in the order they came.
;; Shared layouts lie in the program's memory. They never move, and what one says of a key never changes: so mix can know it.
;; Those that go on from one another share keys and index as long as they are one line; a place from `count` on belongs to a later one.
(use "rt/str.qc")
(use "rt/class.qc")
;; table: header, layout, list (count + identity, then elements), metatable, then the slots it was made with, or where a block with more of them is
(def (count-of (t val)) (load4 (list-of t) 8))
(def R-NEWINDEX (+ R-LUA 48))
(def (count-set (t val) n) (store4 (list-of t) 8 n))
(def (layout-word (t val)) (if (compact? t) (int (of-number t 0)) (load8 t 8)))    ; the layout; tagged like a list if the slots lie in a block of their own, whose address stands where the first was
(def OUT (<< T-MANY TAG))
(def (out-in word) (< word 0))
;; Who is a metatable is asked for its names by the library, so it is never compact.
(def (meta-word (m val)) (load8 m 8))
(def (meta-layout (m val)) val (known-as K-LAYOUT (val (& (meta-word m) LOW-48))))
(def (layout-of (t val)) val (known-as K-LAYOUT (val (& (layout-word t) LOW-48))))
(def (layout-set (t val) (l val)) (store8 t 8 (if (out-in (layout-word t)) (+ (int l) OUT) (int l))))
(def INSIDE 24)            ; a slot counts from 1, so the first is at INSIDE + 8
(def FIRST-SLOT (+ INSIDE 8))
;; A finished program that knows a table's metatable and all of its names makes it without a word for the metatable: the layout holds it (word 80). Such a
;; table can still acquire sparse integer keys.
;; COMPACT: if nobody asks for its elements or who it is, then it has one word in front of its slots, a header
;; that holds the number of the layout (word 104). LISTED-TOO: else layout and list stand where every table has them, and the layout is tagged.
;; Its names stay in the slots that it was made with: what a map of its own has beyond those (word 12 says how many) stands in a block that its layout holds (FAR-SLOTS).
(def FAR-SLOTS 96)
(def SLIM (<< 1 30))
(def LISTED-TOO (<< 1 29))
(def MOST-COMPACT 4096)
(given COMPACT-LAYOUTS (* 8 MOST-COMPACT))   ; while they are chosen. Afterwards R-COMPACTS has layout and metatable of each, two words from 16 times its number on
(given COMPACT-COUNT 8)
(def R-COMPACTS (+ R-LUA 160))
(def R-ASKED (+ R-LUA 168))     ; does the program ask something of the collector (rt/weak.qc)?
(def R-HANDLER (+ R-LUA 176))   ; what `xpcall` has for errors
(def R-METHODS (+ R-LUA 184))   ; what stands behind each under each of METHOD-NAMES, a row of words for each name
(def R-NO-MEMORY (+ R-METHODS 96))      ; what is thrown where the system gives no more, made while there is some
(def (compact? (t val)) (let (at (facts-say F-INSIDE (val 0) t)) (if (>= at 0) (= at 0) (block-on B-COMPACT) (& (load1 t 1) COMPACT) 0)))
(def LISTED-INSIDE (- INSIDE 8))
(def (inside-of (l val)) (let (w (load4 l 20)) (if (& w SLIM) (if (& w LISTED-TOO) LISTED-INSIDE 0) INSIDE)))
(def (inside (t val)) (let (at (facts-say F-INSIDE (val 0) t)) (if (>= at 0) at (compact? t) 0 (if (block-on B-LISTED) (< (load8 t 8) 0) 0) (inside-of (layout-of t)) INSIDE)))
(def (listed-too? (l val)) (and (block-on B-LISTED) (& (load4 l 20) LISTED-TOO)))
;; Only a program has tables that begin otherwise, and only it knows more of one: then the way to the values is worked out from that.
(def (slots-here (t val))
  (if (or (>= (facts-say F-INSIDE (val 0) t) 0) (block-on B-COMPACT) (block-on B-LISTED)) (slots-place t)
    (>= (load8 t 8) 0) (+ (int t) INSIDE)
    (int (known-as K-SLOTS (loadv t (+ INSIDE 8))))))
(def (slots-place (t val))
  (let (at (inside t) slots (+ (int t) at))
    (if (or (!= at INSIDE) (>= (load8 t 8) 0)) slots (int (known-as K-SLOTS (loadv slots 8))))))
;; Does slot P of T stand in the block that its layout holds? Only a few words tell which table can have one.
(def (far-slot? (t val) p)
  (and (block-on B-FAR) (let (at (facts-say F-INSIDE (val 0) t)) (or (< at 0) (= at LISTED-INSIDE))) (< (load8 t 8) 0) (far-met? t p)))
(def (far-met? (t val) p) (and (= (inside t) LISTED-INSIDE) (let (l (layout-of t)) (and (own? l) (> p (added-at l))))))
(def (far-slots (t val)) (int (known-as K-SLOTS (loadv (layout-of t) FAR-SLOTS))))
(def (list-of (t val)) val
  (known-as K-ARRAY (let (at (facts-say F-LIST-AT (val 0) t)) (if (> at 0) (val (+ (int t) at)) (loadv t 16)))))
;; AFAR. A compact table has no list, and its layout never changes. In a program where a number may come to one as a key all the same (lua/facts.qc, FOREIGN),
;; what it gets that way stands in a table of its own, and AFAR says which: pairs of the two in the order they came, and behind those an index by address.
;; Who reads, and finds nothing in the compact table, looks there. It holds nobody: a collection keeps what belongs to those that somebody else has.
(room AFAR 32)               ; where the pairs are, how many, for how many there is room, and may a table of a region be among them?
(def FIRST-AFAR 256)
(def (afar? (t val)) (and (block-on B-AFAR) (compact? t)))
(def (walked-afar? (t val)) (and JS (afar? t)))   ; only JavaScript writes `o[k]` to what may be any of its objects
(def (afar-pair i) (+ (load8 AFAR 0) (<< i 4)))
(def (afar-cell h) (+ (load8 AFAR 0) (<< (load8 AFAR 16) 4) (<< (& h (- (<< (load8 AFAR 16) 1) 1)) 2)))
(closed (afar-of (t val)) val
  (if (= (load8 AFAR 8) 0) (val 0)
    (rec go (h (scrambled (int t)))
      (let (i (load4 (afar-cell h) 0))
        (if (= i 0) (val 0) (= (load8 (afar-pair (- i 1)) 0) (int t)) (loadv (afar-pair (- i 1)) 8) (go (+ h 1)))))))
;; Who may meet a compact one asks so.
(def (list-for (t val)) val (if (afar? t) (list-afar t) (list-of t)))
(def (list-afar (t val)) val (let (o (afar-of t)) (if (= o 0) (loadv ROOTS R-EMPTY-ARRAY) (loadv o 16))))
(closed (afar-indexed)
  (let (n (load8 AFAR 8))
    (clear-bytes (afar-pair (load8 AFAR 16)) (<< (load8 AFAR 16) 3))
    (rec go (i 0)
      (if (< i n)
        (do (rec free (h (scrambled (load8 (afar-pair i) 0))) (let (c (afar-cell h)) (if (load4 c 0) (free (+ h 1)) (store4 c 0 (+ i 1)))))
            (go (+ i 1)))))))
(def (afar-bytes room) (* 24 room))
(rare (afar-grows)
  (let (from (load8 AFAR 0) had (load8 AFAR 16) room (max FIRST-AFAR (* 2 had)) to (map-room (afar-bytes room)))
    (copy8 to from (* 2 (load8 AFAR 8)))
    (if had (sys 11 from (afar-bytes had)))
    (store8 AFAR 0 to) (store8 AFAR 16 room) (afar-indexed)))
(rare (afar-made (t val)) val
  (let (had (afar-of t))
    (if (!= had 0) had
      (let (o (new-table) n (load8 AFAR 8))
        (do (if (= n (load8 AFAR 16)) (afar-grows))
            (store8 (afar-pair n) 0 t) (store8 (afar-pair n) 8 o) (store8 AFAR 8 (+ n 1))
            (rec free (h (scrambled (int t))) (let (c (afar-cell h)) (if (load4 c 0) (free (+ h 1)) (store4 c 0 (+ n 1)))))
            (if (has-rounds?) (store8 HELD-FROM 0 0))   ; both stay until the next collection
            (if (of-round? t) (store8 AFAR 24 1))
            o)))))
;; The round is over, and with it the tables that lay in its region.
(rare (afar-rounded) (store8 AFAR 24 0) (afar-left (load8 REGION 0) (- (load8 REGION 8) (load8 REGION 0)) 0))
(closed (afar-put (t val) (k val) (v val)) (do (raw-set (afar-made t) k v) 0))
;; Byte 1 of its header says where its first value is: 1, or 0 for one that has a metatable. So one look tells a table without any.
(def (bare-table? (t val)) (= (load2 t 0) (header K-TABLE 1 0)))
(def (bare? (t val)) (and (object-word? t) (bare-table? t)))
(def (of-number (t val) i) val (loadv (+ (int (loadv ROOTS R-COMPACTS)) i (<< (load2 t 6) 4)) 0))
;; A compact table with a changing metatable keeps it in its last scanned word.
;; Its layout uses the unknown result of ever-behind instead of a shared pointer.
(def OWN-META -1)
(def (meta-slot (t val)) (+ (int t) (size-of t) -8))
(def (slim-table? (t val))
  (let (at (facts-say F-INSIDE (val 0) t))
    (if (>= at 0) (!= at INSIDE)
      (and (block-on B-LISTED) (< (load8 t 8) 0) (& (load4 (layout-of t) 20) SLIM)))))
(def (meta-of (t val)) val
  (let (cm (facts-say F-INSIDE (val 1) t))
    (if (> cm 0) (loadv (+ (int t) cm -8) 0)
      (compact? t) (let (m (of-number t 8)) (if (= m OWN-META) (loadv (meta-slot t) 0) m))
      (not (slim-table? t)) (loadv t 24) (loadv (layout-of t) 80))))
(def (meta-set (t val) (m val))
  (let (cm (facts-say F-INSIDE (val 1) t))
    (if (= cm 0) 0
      (> cm 0) (store8 (+ (int t) cm -8) 0 m)
      (and (compact? t) (= (of-number t 8) OWN-META)) (store8 (meta-slot t) 0 m)
      (not (slim-table? t)) (do (if (and (not JS) (or (= (load1 t 1) 0) (not (surely-harmless? m)))) (meta-changes t m)) (if (and JS (!= (facts-say F-TURN t m) 0) (!= m 0) (not (list-says? m HARMLESS))) (js-proto-watch m)) (store8 t 24 m) (if (< (load1 t 1) NUMBERS) (store1 t 1 (= m 0))) (if (!= (facts-say F-TURN t m) 0) (class-given t m))) 0)))
(def BEYOND (<< 1 31))     ; with the identity
(def KEYS-AHEAD (<< 1 30))
;; LIST gets an element. Is it that of a prototype, then from now on an index that is missed may be found there. In a finished program nobody relies on that.
(def (proto-grows (list val)) (if (and JS (!= (facts-say F-TURN list list) 0) (& (load4 list 12) HARMLESS)) (proto-index-used)))
;; WATCHED: a table whose metatable has __newindex. Its list counts nothing, so whoever writes an element that isn't known to be there finds that out
;; where a list has to grow, and no other write has to ask. HARMLESS says of a metatable in use that it has none; if it gets one, its tables are looked for.
(def WATCHED (<< 1 29))
(def HARMLESS (<< 1 28))
(def SHARED (<< 1 27))
;; Its last element was taken away once: whoever reads or writes here meets nil at times, and code made for this list answers that itself.
(def EMPTIED (<< 1 26))
(def TYPED (<< 1 25))     ; it counts nothing and holds no elements, but where the bytes are that hold them (js/typed.qc)
(def HOLES (<< 1 24))     ; an array that was made longer than what was put there: what is missing isn't there, in all others it is `undefined`
(def OF-ARRAY (<< 1 23))       ; an array of a class that extends Array: it has another prototype than all others
(def SELF-BITS (- OF-ARRAY 1))  ; what stands below all of these tells one table from another as a key. Who comes after so many shares it
(def V-COUNT 40)
(def (typed-count (list val)) (load8 list V-COUNT))
(def (typed? (list val)) (& (load4 list 12) TYPED))   ; asked of any, as `shared?` is: a collection comes by here, and what makes numbers would be there twice
(def (shared? (list val)) (& (load4 list 12) SHARED))   ; only in JavaScript, but asked of any: so what grows and hashes is there once for both
(def (list-says? (t val) bit) (& (load4 (list-of t) 12) bit))
(def R-HARMLESS-ARRAY (+ R-LUA 152))   ; the list of metatables that hold no numbers
(def (numberless? (m val)) (= (list-of m) (loadv ROOTS R-EMPTY-ARRAY)))
(def (harmless-now (m val)) (do (store8 m 16 (loadv ROOTS R-HARMLESS-ARRAY)) 1))
(def (surely-harmless? (m val))
  (or (if (block-on B-WEAK) 0 (= (facts-say F-EQ-OR-META m m) 0))
      (if (= m 0) 0 (numberless? m) (if (and (= (meta-word m) (load8 INDEX-ONLY 0)) (not (asks-collector?))) (harmless-now m) 0) (list-says? m HARMLESS))))
(def (beyond? (list val)) (>> (load4 list 12) 31))
(def (keys-ahead? (list val)) (& (load4 list 12) KEYS-AHEAD))
(def (room-in-list (list val)) (- (block-room list) 1))
(def (list-set (t val) (l val)) (do (kept-from t) (store8 t 16 l)))   ; another list for a table that may be older
;; More than a page is cleared in wide pieces. That is a call, behind which less is known, so it has to be worth it.
(def (new-list-at at n) val
  (let (bytes (+ 16 (<< n 3))) (if (> bytes 4096) (allocate-wide K-ARRAY at 2 bytes 8) (object-in K-ARRAY at 2 bytes))))
(rare (give-list (t val)) (do (list-set t (new-list-at (grows-in t) 0)) 0))
(closed (list-made (t val))
  (if (= (list-of t) (loadv ROOTS R-EMPTY-ARRAY)) (give-list t)
    (= (list-of t) (loadv ROOTS R-HARMLESS-ARRAY)) (do (give-list t) (store4 (list-of t) 12 HARMLESS))
    (shared? (list-of t)) (do (unshare-list t (list-of t)) 0) 0))
(rare (unshare-list (t val) (list val)) val
  (let (n (load4 list 8) r (new-list-at (grows-in t) n))
    (do (store4 r 8 n)
        (store4 r 12 (& (load4 list 12) (^ SHARED -1)))
        (copy (+ (int r) 16) (+ (int list) 16) (<< n 3))
        (list-set t r) r)))
(closed (goes-beyond (t val) ahead) (do (list-made t) (store4 (list-of t) 12 (| (load4 (list-of t) 12) (if ahead (| BEYOND KEYS-AHEAD) BEYOND)))))
;; so many places of the list may hold a value
(def (listed (t val)) (list-places (list-for t)))
(def (list-places (l val)) (if (beyond? l) (room-in-list l) (typed? l) (typed-count l) (load4 l 8)))
(def (table? (v val)) (= (kind-of v) K-TABLE))
;; layout: header, count 4 and where its last key stands 4, mask of the index 4, what a table has behind its slots 4, own, keys, index (4 bytes each: place + 1), first one that goes on from it, next one beside it,
;; and a word with a bit for each of its keys, chosen by the key's hash: a key whose bit is 0 isn't there. Bit 0 is always set, as a text without a hash has 0 there.
(def LAYOUT-ROOM 112)    ; word 80 is the metatable of compact tables, word 104 their complete header, word 96 the layout that takes over what this one is too narrow for
;; FIXED, word 88: a layout that only one table has may say of its slots 1 to 63 that one keeps the function that it holds. So whoever finds this layout
;; knows the function, and a write of anything else gives the table another layout.
;; In JS the names of the library stand before those of the program, so a layout of more than 63 names says it of its slots 64 to 255 in words 112 to 128, and bit 0 of word 88 that it does.
(def MOST-FIXED (+ 64 (* 192 JS)))
(def (layout-room names) (if (and JS (> names 63)) (+ LAYOUT-ROOM 24) LAYOUT-ROOM))
(def (fixed-word p) (if (or (not JS) (< p 64)) 88 (+ 104 (<< (>> p 6) 3))))
(def (fixed? (l val) p) (and p (< p MOST-FIXED) (& (>> (load8 (+ (int l) (fixed-word p)) 0) (& p 63)) 1)))
(def (fixed! (l val) p)
  (let (w (+ (int l) (fixed-word p)))
    (store8 w 0 (| (load8 w 0) (<< 1 (& p 63)))) (if (> p 63) (store8 l 88 (| (load8 l 88) 1)))))
(def (fixed-as (r val) (l val))
  (do (store8 r 88 (load8 l 88)) (if (and JS (& (load8 l 88) 1)) (do (store8 r 112 (load8 l 112)) (store8 r 120 (load8 l 120)) (store8 r 128 (load8 l 128))))))
(def (perhaps-in? (l val) (k val)) (& (>> (load8 l 64) (& (stored-hash k) 63)) 1))
(def (keys-count (l val)) (load4 l 8))
(def (added-at (l val)) (load4 l 12))
(def (own? (l val)) (load8 l 24))
(def (keys-of (l val)) val (loadv l 32))
(def (index-of (l val)) val (loadv l 40))
(def MOST-SHARED 128)     ; that go on from one layout
(def MOST-NAMES 32768)    ; in a layout; more than that only a table with all names of a program has
(def (at (b val) i) val (loadv (+ (int b) (<< i 3)) 8))
(def (at-set (b val) i (v val)) (store8 (+ (int b) (<< i 3)) 8 v))
(def R-EMPTY 0)
(def R-LAST-ID 8)
(def R-EMPTY-ARRAY 16)
;; Smallest power of two covering n slots, with a power-of-two minimum.
(def (capacity n least) (<< 1 (bits-of (- (max n least) 1))))
(closed (new-layout count room own) val
  (let (size (capacity (+ room (>> room 2)) (if own 8 16))
        keys (room-for K-VALS 1 (+ 8 (* 8 room)) own) index (room-for K-BYTES PLAIN (+ 8 (* 4 size)) own) l (room-for K-LAYOUT 4 (layout-room room) own))
    (do (store8 l 64 1) (store8 l 72 -1) (store8 l 8 count) (store8 l 16 (- size 1)) (store8 l 24 own) (store8 l 32 keys) (store8 l 40 index) l)))
(def (table-bytes (l val) inside bytes) (+ inside 8 (* 8 (slots-room l)) bytes))
;; A list inside the table is at LIST-AT. Install its address once, before filling it.
(def (plain-table-with (l val) (list val)) val
  (let (inside (if (block-on B-LISTED) (inside-of l) INSIDE) size (table-bytes l inside 0)
        slim (!= inside INSIDE) first (if slim (= (load8 l 80) 0) 1)
        t (allocate-in K-TABLE HEAP (header K-TABLE first size) size 24 size))
    (do (store8 t 8 (if slim (+ (int l) OUT) (int l))) (store8 t 16 list) t)))
(def (plain-table at bytes numbers (l val) list-at) val
  (let (h (if (block-on B-COMPACT) (load8 l 104) 0))
    (if h
      (let (size (header-size h))
        (allocate-in K-TABLE at h size 8 (if (not (block-on B-CLEAR-COMPACT)) 8 (block-on B-SUFFIX) (- size (<< numbers 3)) size)))
      (let (inside (if (block-on B-LISTED) (inside-of l) INSIDE) size (table-bytes l inside bytes))
        (let (slim (!= inside INSIDE)
              first (if numbers (+ NUMBERS numbers) (and (block-on B-PLAIN-LIST) slim (& (load4 l 20) PLAIN-LIST)) NUMBERS slim (= (load8 l 80) 0) 1)
              prefix (if (= first NUMBERS) size 24)
              t (if (> bytes 512) (allocate-wide K-TABLE at first size prefix) (allocate-in K-TABLE at (header K-TABLE first size) size prefix size)))
          (do (store8 t 8 (if slim (+ (int l) OUT) (int l))) (store8 t 16 (if list-at (val (+ (int t) list-at)) (loadv ROOTS R-EMPTY-ARRAY))) t))))))
;; How many slots a table with this layout was made with. One without any has room for where they will be, but for one that never gets some.
(def (slots-room (l val)) (let (n (keys-count l)) (+ n (= (| n (load4 l 20)) 0))))
;; What a table has room for: its size says it where nothing else lies behind its slots.
(def (room-in-layout (t val) (l val)) (if (load4 l 20) (keys-count l) (- (>> (size-of t) 3) (/ FIRST-SLOT 8))))
;; Behind the slots stand so many plain numbers, or a list with room for ROOM elements, if the facts say that none ever gets another place. If it is FULL
;; nobody asks how many there are, so it has them all from the start.
(def FULL 128)
(def PLAIN-LIST 32)
(def BOOL-LIST 16)
(def BASE-0 8)
(def MAY-MOVE 64)   ; it is only where the list begins: a longer one gets another place
(rare (bool-list-slow? (t val)) (let (w (load4 (layout-of t) 20)) (and (& w FULL) (& w BOOL-LIST))))
(rare (base-0-slow? (t val)) (let (w (load4 (layout-of t) 20)) (and (& w FULL) (& w BASE-0))))
(def (list-bytes more) (+ 16 (if (& more BOOL-LIST) (& (+ (>> more 8) 7) -8) (<< (>> more 8) 3))))
(def (with-room room full) (+ (<< room 8) (if full FULL 0)))
(def (more-behind (l val)) (& (load4 l 20) (- LISTED-TOO 1)))
(def (room-behind (l val)) (>> (more-behind l) 8))
(def (list-from (l val)) (+ (inside-of l) 8 (* 8 (keys-count l))))
(def (extra-bytes more) (if (< more FULL) (<< more 3) (list-bytes more)))
(def (table-more spot (l val) more) val
  (if (< more FULL) (plain-table spot (extra-bytes more) more l 0)
    (let (room (>> more 8) at (list-from l) t (plain-table spot (extra-bytes more) 0 l at) list (val (+ (int t) at)))
      (do (store8 list 0 (header K-WITHIN (/ at 8) (list-bytes more))) (if (& more FULL) (store8 list 8 room)) t))))
(def (new-table) val (table-with (loadv ROOTS R-EMPTY)))
(late (table-with (l val)) val (if (load4 l 20) (table-more HEAP l (more-behind l)) (plain-table HEAP 0 0 l 0)))
;; A table that is expected to get so many names in all.
(def (table-expecting at (l val) names) val
  (if (load4 l 20) (table-more at l (more-behind l)) (plain-table at (<< (max 0 (- names (slots-room l))) 3) 0 l 0)))
(def (tables-start) (do (letters-start) (store8 ROOTS R-EMPTY (new-layout 0 4 0)) (store8 ROOTS R-EMPTY-ARRAY (room-for K-ARRAY 2 16 0)) (store8 ROOTS R-HARMLESS-ARRAY (room-for K-ARRAY 2 16 0)) (store4 (loadv ROOTS R-HARMLESS-ARRAY) 12 HARMLESS) 0))

;; Only a table used as a key or shown needs an identity. List growth copies it with the count.
(closed (key-identity (b val))
  (let (id (& (load4 b 12) SELF-BITS))
    (if id id (let (n (+ 1 (& (load8 ROOTS R-LAST-ID) (>> SELF-BITS 1)))) (do (store8 ROOTS R-LAST-ID n) (store4 b 12 (| (load4 b 12) n)) n)))))
(closed (table-identity (k val))
  (do (list-made k) (key-identity (list-of k))))
(closed (identity-of (k val))
  (key-identity (if (= (raw-kind k) K-TABLE) (do (list-made k) (list-of k)) k)))
(rare (hash-string (k val)) (str-hash k))
(rare (hash-boxed (k val)) (scrambled (load8 k 8)))
(rare (hash-big (k val)) (hash-word (load8 k 8) (load8 k 16)))
(def (fast-table-id (k val))
  (let (id (& (load4 (list-of k) 12) SELF-BITS)) (if id id (table-identity k))))
;; Small enough to open at a lookup: the two common keys first, the rest and an uncached hash stay cold.
(def (hash-table-key (k val)) (scrambled (fast-table-id k)))
(def (hash-string-key (k val)) (let (s (stored-hash k)) (if s s (hash-string k))))
(def (hash-rest (k val) kind)
  (if (or (is-function kind) (= kind K-THREAD)) (scrambled (let (id (& (load4 k 12) SELF-BITS)) (if id id (key-identity k))))
    (= kind K-INT) (hash-boxed k)
    (and JS (= kind K-BIG)) (hash-big k)
    (scrambled (int k))))
(def (hash-key (k val) kind)
  (if (= kind K-STR) (hash-string-key k)
    (= kind K-TABLE) (hash-table-key k)
    (hash-rest k kind)))
(def (hash-of (k val)) (hash-key k (raw-kind k)))
;; Distinct words can still be equal strings or boxed integers. Both keys have already been hashed.
(rare (big-alike? (a val) (b val)) (let (n (load8 a 8)) (and (= n (load8 b 8)) (= (load2 a 6) (load2 b 6)) (rec go (i 0) (or (= i n) (and (= (load4 (+ (int a) (<< i 2)) 16) (load4 (+ (int b) (<< i 2)) 16)) (go (+ i 1))))))))
(rare (same-contents (a val) (b val))
  (case (raw-kind a)
    K-STR (if (str? b) (if (= (stored-hash a) (stored-hash b)) (str-same a b) 0) 0)
    K-INT (if (boxed? b) (= (load8 a 8) (load8 b 8)) 0)
    K-BIG (and (= (raw-kind b) K-BIG) (big-alike? a b))
    0))
;; Increasing the stride by one visits every bucket of a power-of-two index once before repeating.
;; Insertion, lookup and the short name probe all follow this order.
;; A bucket filled by a later layout was empty when this layout was made.
(closed (place-of (l val) (k val))
  (let (kind (raw-kind k)) (place-for l k (hash-key k kind) kind)))
(closed (place-for (l val) (k val) h kind)
  (if (= (& (>> (load8 l 64) (& h 63)) 1) 0) -1
    (let (idx (+ (int (index-of l)) 8) mask (load4 l 16) cnt (keys-count l) keys (+ (int (keys-of l)) 8))
      (rec go (h h stride 1)
        (let (i (- (load4 (+ idx (<< (& h mask) 2)) 0) 1))
          (if (not (u< i cnt)) -1
            (let (key (loadv (+ keys (<< i 3)) 0))
              (or (= key k) (and (or (= kind K-STR) (= kind K-INT) (and JS (= kind K-BIG))) (same-contents key k)))) i
            (go (+ h stride) (+ stride 1))))))))
;; Where whole number i of a list stands among the names, or -1. Nearly always the word of bits says that it isn't there.
(def (number-among (l val) (k val))
  (let (h (scrambled (int k))) (if (& (>> (load8 l 64) (& h 63)) 1) (place-for l k h 0) -1)))
(closed (key-put (l val) p (k val))
  (at-set (keys-of l) p k)
  (let (h (hash-of k) idx (+ (int (index-of l)) 8) mask (load4 l 16))
    (store8 l 64 (| (load8 l 64) (<< 1 (& h 63))))
    (rec go (h h stride 1)
      (let (b (+ idx (<< (& h mask) 2)))
        (if (load4 b 0) (go (+ h stride) (+ stride 1)) (store4 b 0 (+ p 1)))))))
;; What the program's globals hold is as good as written in the program if nobody writes it twice: those that somebody did have a bit here.
(room VARIES 32)
(def (varies? p) (or (>= p MOST-FIXED) (& (>> (load8 (+ VARIES (<< (>> p 6) 3)) 0) (& p 63)) 1)))
(rare (varies! p) (if (< p MOST-FIXED) (let (w (+ VARIES (<< (>> p 6) 3))) (store8 w 0 (| (load8 w 0) (<< 1 (& p 63)))))))
(rare (no-longer-fixed (t val) p (v val))
  (if (!= (loadv (slot-at t p) 0) v)
    (let (l (layout-of t) r (layout-twin l))
      (do (if (and JS (= t (loadv ROOTS R-GLOBALS))) (varies! p))
          (let (w (+ (int r) (fixed-word p))) (store8 w 0 (& (load8 w 0) (^ (<< 1 (& p 63)) -1))))
          (if (= (load8 l 72) -1) (store8 r 72 -1) (store8 r 72 (if (> p SHAPED) (load8 r 72) (| (load8 r 72) (<< ANY-SHAPE (shape-at p))))))
          (layout-set t r)))) 0)
;; SHAPES: what the first 15 slots have held, four bits each: a float (1), a small whole number (2), a table (4), nil (8). More than one of the first three, or anything else, is ANY-SHAPE.
;; Bit 60 is always set, so that a collector never takes the word for an address. Live code may count on it once the sign is set: then it stays, and what doesn't fit gets the wider layout.
(def SHAPED 15) (def ANY-SHAPE 15) (def NO-SHAPES (<< 1 60))
(def (shape-at p) (<< (- p 1) 2))
(def (slot-type (l val) p)
  (let (ts (load8 l 72)) (if (= ts -1) ANY-SHAPE (> p SHAPED) (if (fixed? l p) 0 ANY-SHAPE) (let (s (& (>> ts (shape-at p)) 15) one (& s 7)) (if (and (& one (- one 1)) (!= one 3)) ANY-SHAPE s)))))
(def (fits? ty (v val)) (if (= ty ANY-SHAPE) 1 (fits-shape? ty v)))
;; One bit for each kind, and the commonest kind first: a store whose shape is only read at its site asks for no other.
;; Behind the question for nil one bound tells an object: 0 is out already, and with it the way that comes out is one range.
(late (fits-shape? ty (v val))
  (if (and (& ty 2) (small? v)) 1
      (and (& ty 1) (float? v)) 1
      (and (>> ty 3) (= v 0)) 1
      (& ty 4) (if (>> ty 3) (and (u< (int v) ONE-TAG) (or (table? v) (= v JS-NULL))) (table? v)) 0))
(def (val-shape (v val)) (if (= v 0) 8 (float? v) 1 (small? v) 2 (table? v) 4 (= v JS-NULL) 12 ANY-SHAPE))
(closed (wide-enough (l val) shapes) val
  (let (old (load8 l 72) all (| old shapes))
    (if (= all old) l
      (>= old 0)
        (let (n (keys-count l) mask (if (and (> n 0) (<= n SHAPED) (= (load8 l 88) 0)) (- (<< 1 (shape-at (+ n 1))) 1) 0))
          (store8 l 72 (if (and mask (= (& all mask) mask)) -1 all)) l)
      (loadv l 96) (wide-enough (loadv l 96) shapes)
      (let (r (layout-twin l)) (do (store8 r 72 (& all (- LOWEST 1))) (store8 l 96 r) r)))))
;; one with the same keys in the same places
(def (layout-twin (l val)) val
  (let (n (keys-count l) r (layout-copy l n (max n 4) 0)) (do (store8 r 8 (load8 l 8)) (store8 r 80 (load8 l 80)) (fixed-as r l) r)))
(rare (record-shape (t val) p (v val))
  (let (l (layout-of t))
    (if (fixed? l p) (no-longer-fixed t p v)
        (or (own? l) (> p SHAPED)) 0 (let (r (wide-enough l (<< (val-shape v) (shape-at p)))) (if (!= r l) (layout-set t r) 0)))))
;; The one that a table of layout l gets where r goes on from l.
(def (layout-behind (l val) (r val)) val
  (if (= (load8 r 72) -1) r (wide-enough r (& (load8 l 72) (- (<< 1 (shape-at (+ (min (keys-count l) SHAPED) 1))) 1)))))
;; Where nobody asks for shapes, a value goes to its place at once.
(def (put-slot (t val) p (v val)) val
  (if (or (= (facts-say F-SLOT-TYPE (val 0) v) ANY-SHAPE) (= (load8 (layout-of t) 72) -1)) 0 (put-shaped t p v))
  (store8 (slot-here t p) 0 v) v)
;; What the library makes again and again holds the same kinds each time: nobody asks, and its values go to their places at once.
(def (holds-any (l val)) val (do (store8 l 72 -1) l))
(def (put-known at p (v val)) (store8 (+ at (<< p 3)) 0 v))
;; Most stores are of these two kinds: to ask so is half the work.
(def (fits-often? shapes p (v val)) (and (<= p SHAPED) (let (ty (& (>> shapes (shape-at p)) 15)) (if (= ty 4) (table? v) (= ty 2) (small? v) (= ty ANY-SHAPE)))))
(def (put-shaped (t val) p (v val))
  (let (l (layout-of t)) (if (not (or (fits-often? (load8 l 72) p v) (fits? (slot-type l p) v))) (record-shape t p v))))
;; a layout with the first n keys of l and room for more
;; A layout that comes from l asks for shapes if l does: all come from the empty one, and who wants them says it there. What stood in the tables made so far isn't known.
(def (shapes-on) (store8 (loadv ROOTS R-EMPTY) 72 NO-SHAPES))
(def (shapes-from (l val))
  (let (s (load8 l 72))
    (if (= s -1)
      (if (= (load8 (loadv ROOTS R-EMPTY) 72) -1) -1
        (| NO-SHAPES (- (<< 1 (shape-at (+ (min (keys-count l) SHAPED) 1))) 1)))
      (& s (- LOWEST 1)))))
(closed (layout-copy (l val) n room own) val
  (let (r (new-layout n room own) from (keys-of l))
    (store4 r 20 (load4 l 20))   ; the same lies behind the slots of its table
    (if (not own) (store8 r 72 (shapes-from l)))
    (rec go (i 0) (if (< i n) (do (if (at from i) (key-put r i (at from i))) (go (+ i 1))) r))))

;; The shared layout behind l when k comes next; 0 if there is none and k is no name of the program, or if too many go on from l.
;; A name of the program stands there only once, so its address says enough.
(closed (layout-with (l val) (k val)) val
  (let (n (keys-count l) name (lasts? k))
    (rec go (x (loadv l 48) before l many 0)
      (if (= x 0) (if (and name (< n MOST-NAMES) (< many MOST-SHARED)) (layout-new l k) x)
        (let (key (at (keys-of x) (added-at x))) (or (= key k) (and (not name) (same-contents key k)))) (if (> many 2) (layout-first l before x) x)
        (go (loadv x 56) x (+ many 1))))))
;; What was asked for last comes first: so the usual ones are found at once among many, as the length of an array is, which goes on from the empty layout as all else does.
(rare (layout-first (l val) (before val) (x val)) val (do (store8 before 56 (loadv x 56)) (store8 x 56 (loadv l 48)) (store8 l 48 x) x))
;; The same for an object of the library: there is one, however many others came first.
(def (layout-sure (l val) (k val)) val (let (x (layout-with l k)) (if (= x 0) (layout-new l k) x)))
;; The first shared layout gives a name its preferred slot. Later layouts use it if free and near: each slot that they pass over is a word less in every table. A name
;; that is further off gets a new one: the library names some that a program has in many tables, and has but one table itself.
;; JavaScript tells names in the order in which they came, so there none is passed over or filled later.
(def GAP (- 1 JS))
(rare (layout-new (l val) (k val)) val
  (let (keys (keys-of l) n (keys-count l)
        h (if (u< (- (home-of k) 1) (+ n GAP 1)) (- (home-of k) 1) (do (store2 k 6 (+ n 1)) n))
        p (if (and (< h n) (or JS (!= (at keys h) 0))) n h) count (if (< p n) n (+ p 1))
        r (if (and (= (loadv l 48) 0) (>= p n) (<= count (block-room keys)))
            (let (r (room-for K-LAYOUT 4 (layout-room count) 0)) (do (store8 r 64 (load8 l 64)) (store8 r 72 (shapes-from l)) (store8 r 16 (load8 l 16)) (store8 r 32 keys) (store8 r 40 (index-of l)) r))
            (layout-copy l n (* 2 count) 0)))
    (do (store4 r 8 count) (store4 r 12 p) (key-put r p k) (store8 r 56 (loadv l 48)) (store8 l 48 r) (store8 r 80 (load8 l 80)) (fixed-as r l) r)))

;; Tagged integers 1 through count are consecutive. All other keys fall outside the unsigned range.
(def LIST-BASE (- 1 JS))
(def (list-index (k val)) (if (int? k) (- (int-of k) LIST-BASE) -1))
(def (list-key i) val (int-word (+ i LIST-BASE)))
;; An integer expression of Lua can reach a lookup before it is boxed. Only immediate keys use BEYOND.
(def (outside-list (t val) (k val) i) val
  (if (or JS (small? (list-key i))) (if (and JS (!= (facts-say F-BIG (val 0) (val 0)) 0) (typed? (list-of t))) (typed-get (list-of t) i) (beside t i)) (slot-get (hash-slot t k))))
(def (integer-get (t val) (k val)) val
  (let (i (list-index k) list (list-of t)) (if (u< i (load4 list 8)) (at list (+ i 1)) (outside-list t k i))))
;; The same where t may be a compact one.
(def (integer-far (t val) (k val)) val (let (t (with-list t)) (if (= t 0) t (integer-get t k))))
;; Field slots are interior pointers. Read or update before any allocation can move the table.
(def (field-get (t val) (k val)) val
  (slot-get (field-slot t k)))
(def (slot-get slot) val (if slot (loadv slot 0) (val 0)))
(def (slot-or-hash (t val) (k val) p) (if p (slot-at t p) (hash-slot t k)))
(def (field-slot (t val) (k val))
  (slot-or-hash t k (home-place t k)))
;; Every object used as a key has a second word. Only strings set a hint there. Verify it for every key.
(def (home-place (t val) (k val))
  (if (or (number-or-plain? k) (not (object-word? k))) 0 (compact? t) (home-in-compact t k) (checked-place (layout-of t) k)))
(rare (home-in-compact (t val) (k val)) (checked-place (known-as K-LAYOUT (of-number t 0)) k))
(def (slot-here (t val) p) (let (fixed (facts-say F-SLOTS-AT (val 0) t)) (+ (if (> fixed INSIDE) fixed (far-slot? t p) (far-slots t) (>= fixed 0) (+ (int t) fixed) (= fixed -2) (int (known-as K-SLOTS (loadv t FIRST-SLOT))) (slots-here t)) (<< p 3))))
(def (slot-at (t val) p) (let (fixed (facts-say F-SLOTS-AT (val 0) t)) (+ (if (> fixed INSIDE) fixed (far-slot? t p) (far-slots t) (>= fixed 0) (+ (int t) fixed) (= fixed -2) (int (known-as K-SLOTS (loadv t FIRST-SLOT))) (slots-place t)) (<< p 3))))
(def (nth-slot (t val) i) val (loadv (slot-at t (+ i 1)) 0))
(def (nth-slot-set (t val) i (v val)) (store8 (slot-at t (+ i 1)) 0 v))
(def (slot-place (t val) at) (>> (- at (slots-place t)) 3))
;; A hint can come from a larger layout. Slot zero reads the odd header, which cannot equal an object address.
(closed (checked-place (l val) (k val))
  (let (p (home-of k)) (if (key-at? l k p) p 0)))
(closed (key-at? (l val) (k val) p)
  (and (u< (- p 1) (keys-count l)) (= (load8 (+ (int (keys-of l)) (<< p 3)) 0) k)))
;; What stands under whole number k outside the list. That changes nothing.
(def (beside-own (t val) i) val
  (let (list (list-of t))
    (if (not (beyond? list)) (if (and JS (typed? list)) (typed-get-plain list i) (val 0))
      (let (room (room-in-list list))
        (if (and (not JS) (u< i room)) (at list (+ i 1))
          (let (v (if (u< i room) (at list (+ i 1)) (val 0)))
            (if v v
              (let (l (layout-of t))
                (if (not (own? l)) v
                  (let (k (int-word (+ i LIST-BASE)) p (place-for l k (scrambled (int k)) 0)) (if (< p 0) (val 0) (nth-slot t p))))))))))))
(quiet (beside (t val) i) val (if (walked-afar? t) (beside-afar t i) (beside-own t i)))
;; Lua has no such tables: there it is no call.
(def (with-list (t val)) val (if JS (with-list-afar t) t))
(def (for-list (t val)) val (if JS (for-list-afar t) t))
(rare (with-list-afar (t val)) val (if (walked-afar? t) (afar-of t) t))
(rare (for-list-afar (t val)) val (if (walked-afar? t) (afar-made t) t))
;; What does the same with the other table is a function of its own: one that asks for a form and calls itself would call what it is being made from.
(rare (afar-slot (t val) (k val)) (let (o (afar-of t)) (if (= o 0) 0 (hash-slot o k))))
(rare (beside-afar (t val) i) val (let (o (afar-of t)) (if (= o 0) o (beside-own o i))))
(rare (next-afar (t val) i) (let (o (afar-of t)) (if (= o 0) -1 (next-place o i))))
;; Key or value of a place of a compact table: its own fields stand between the list and the names of the other one.
(rare (place-afar (t val) i key) val
  (let (l (layout-of t) own (keys-count l) o (afar-of t) n (if (= o 0) 0 (list-places (list-of o))) p (- i n) q (if (< p 0) i (- i own)))
    (if (u< p own) (if key (at (keys-of l) p) (loadv (+ (int t) 8 (<< p 3)) 0))
      key (place-key o q) (place-value o q))))
(rare (after-afar (t val) (k val)) (let (o (afar-of t)) (if (= o 0) -1 (place-after o k))))
(quiet (hash-slot (t val) (k val))
  (let (i (place-of (layout-of t) k))
    (if (< i 0) (if (walked-afar? t) (afar-slot t k) 0) (slot-at t (+ i 1)))))

(def (raw-set (t val) (k val) (v val)) (let (list (list-of t)) (set-in t k v list (load4 list 8) 1)))
;; A value over another in its place is the usual write. All else stands once for those who can't know which it is.
(def (set-in (t val) (k val) (v val) (list val) n raw)
  (let (i (list-index k))
    (if (u< i n)
      (let (list (if (and JS (facts-say F-SHARED (val 0) t) (shared? list)) (unshare-list t list) list))
        (do (at-set list (+ i 1) v) (if (!= v 0) 0 (do (seldom v) (nil-there t list i n)))))
      raw (list-grows t i k v list n) (grows-or-asks t i k v list n))))
;; The last of N elements goes, and with it each nil in front of it.
(def (list-drops (list val) n)
  (do (at-set list n (val 0)) (if (and (> n 1) (= (at list (- n 1)) 0)) (list-ends list (- n 1)) (do (store4 list 8 (- n 1)) 0))))
(def (nil-there (t val) (list val) i n) (if (and (= i (- n 1)) (= (told 12 (val 0) t) (val 0))) (list-ends list i) 0))
(def (at-end? i (list val) n (v val)) (and (= i n) (!= v 0) (not (keys-ahead? list))))   ; a WATCHED one never is
;; Two functions, so that the first, which touches nothing but the list, says so.
(late (list-grows (t val) i (k val) (v val) (list val) n)
  (let (i (if (and (number-or-plain? v) (= (facts-say F-INSIDE (val 0) t) LISTED-INSIDE)) i (rarely i)))
    (if (at-end? i list n v) (at-end t list i v) (list-beyond t i k v))))
;; An array that has been told its size, or that fills up in front of its end, stays as long as it is.
(ahead (grows-or-asks (t val) i (k val) (v val) (list val) n)
  (let (i (rarely i))
    (do (if (at-end? i list n v) (at-end t list i v) JS (list-beyond t i k v) (set-beyond t i k v))
        (if JS (let (known (facts-say F-PLACE (js-length) t) p (if (> known 0) known (home-place t (js-length))) n (if (as-number? known) (number-at t known) p (loadv (slot-at t p) 0) (val 0))) (if (and (small? n) (u< i (int48 n))) 0 (js-longer t i))) 0))))
(def (at-end (t val) (list val) n (v val)) (do (proto-grows list) (if (roomy? list (+ n 1)) (list-end-in list n v) (list-push t v))))
(def (list-end-in (list val) n (v val)) (do (at-set list (+ n 1) v) (store4 list 8 (+ n 1)) 0))
;; In Lua no whole number that the list has room for stands outside it, so nobody has to look there for one. A list that got more room than FROM takes those
;; that it has room for now.
(rare (list-fetches (t val) from)
  (let (list (list-of t) room (room-in-list list) l (layout-of t))
    (if (or (not (own? l)) (>= from room)) 0
      (let (keys (keys-of l) end (keys-count l))
        (rec go (i 0)
          (if (< i end)
            (let (k (list-index (at keys i)) at-slot (slot-at t (+ i 1)))
              (do (if (and (u< k room) (load8 at-slot 0)) (do (at-set list (+ k 1) (loadv at-slot 0)) (store8 at-slot 0 (val 0))))
                  (go (+ i 1))))
            0))))))
;; A list that others read too is copied first, as it may need more room than it has.
(rare (list-beyond (t val) i (k val) (v val))
  (let (t (for-list t) list (let (l (list-of t)) (if (and JS (shared? l)) (unshare-list t l) l)) n (load4 list 8) room (room-in-list list))
    (if (and JS (typed? list)) (typed-set list i v)
      (and (= i n) (!= v 0) (not (list-says? t WATCHED)))
        (list-push t v)
      (and (or (u< i room) (and (!= v 0) (if (beyond? list) (and (u< i (+ room MOST-GAP)) (near-others? list i (- room 1))) (u< i (+ n MOST-GAP))))) (or (and (not JS) (u< i room)) (not (and (own? (layout-of t)) (>= (number-among (layout-of t) (list-key i)) 0)))))
        (let (list (if (>= i room) (let (l (block-grown K-ARRAY t list (+ 1 (capacity (+ i 1) FIRST-ROOM)))) (list-set t l) (if (and (not JS) (keys-ahead? l)) (list-fetches t room) 0) l) list))
          (proto-grows list)
          (if (and (not JS) (!= v 0) (not (keys-ahead? list)) (not (list-says? t WATCHED)) (= i (+ n 1)))
            (store4 list 8 (+ i 1))
            (if (not (keys-ahead? list)) (goes-beyond t 1)))
          (at-set list (+ i 1) v) 0)
      (field-set t k v (field-slot t k)))))
;; A key so far behind the last may make the list longer: room for that is less than a hash with one key takes. Where the last is isn't known once some are missing, so
;; one of those right in front of it has to be there: the keys 1, 2, 4, 8 and so on would double the list each time.
(def MOST-GAP 24)
(def (near-others? (list val) i k) (and (>= k 0) (> k (- i MOST-GAP)) (or (!= (at list (+ k 1)) 0) (near-others? list i (- k 1)))))
(rare (list-ends (list val) n)
  (rec go (n (do (store4 list 12 (| (load4 list 12) EMPTIED)) n)) (if (and (> n 0) (= (at list n) 0)) (go (- n 1)) (do (store4 list 8 n) 0))))
;; Split an embedded list from its table before growing it. The last object can grow in place,
;; and if it moves the collector no longer sees the old elements as part of the table.
(closed (block-grown kind (t val) (b val) room) val   ; for table t
  (if (lies-in-table? (load8 b 0))
    (do (store4 t 2 (- (int b) (int t))) (store2 b 0 (header K-ARRAY 2 0))))
  (let (bytes (* 8 (+ room 1)) had (size-of b))
    (if (= b (loadv ROOTS R-EMPTY-ARRAY)) (object-in K-ARRAY (grows-in t) 2 bytes)
      (grow-object b had (- bytes had)) b
      (let (r (allocate-wide kind (grows-in t) (if (= kind K-ARRAY) 2 1) bytes (size-of b)))
        (copy8-wide (+ (int r) 8) (+ (int b) 8) (block-room b))
        (if (and (= kind K-ARRAY) (shared? b)) (store4 r 12 (& (load4 r 12) (^ SHARED -1))))
        r))))
(def FIRST-ROOM 2)
(rare (list-push (t val) (v val))
  (let (t (for-list t) list (list-of t) n (load4 list 8))
    (proto-grows list)
    ;; A last block extends cheaply by one page. When copying is necessary
    ;; grow by at least half, so repeated appends stay amortized constant.
    (let (list (if (roomy? list (+ n 1)) list
                  (let (extra (max FIRST-ROOM (min (- n FIRST-ROOM) (max (/ PAGE 8) (>> n 1))))
                        l (if (and (> extra (/ PAGE 8)) (not (lies-in-table? (load8 list 0)))
                                   (grow-object list (size-of list) PAGE)) list
                            (block-grown K-ARRAY t list (+ 1 n extra))))
                    (list-set t l) (if (and (not JS) (keys-ahead? l)) (list-fetches t (+ n 1)) 0) l)))
      (list-end-in list n v)
      ;; the key may have stood among the fields, and the ones behind it still do
      (if (keys-ahead? list) (list-takes t (+ n 1)) 0))))
(closed (list-takes (t val) n)
  (let (list (list-of t) room (room-in-list list)
        n (rec go (n n) (if (and (< n room) (at list (+ n 1))) (go (+ n 1)) n)))
    (do
      (store4 list 8 n)
      (if (and (own? (layout-of t)) (or JS (>= n room)))
        (let (l (layout-of t) old (place-of l (list-key (- n 1))) p (place-of l (list-key n)))
          (do
            (if (>= old 0) (do (nth-slot-set t old (val 0)) 0) 0)
            (if (< p 0) 0
              (let (v (nth-slot t p)) (if (= v 0) 0 (do (nth-slot-set t p (val 0)) (list-push t v)))))))
        0))))

;; What a table gets as its metatable, seldom one that is known to be harmless and hardly ever another than before.
(rare (meta-changes (t val) (m val))
  (do (if (list-says? t WATCHED) (let (l (list-of t)) (do (store4 l 12 (& (load4 l 12) (^ WATCHED -1))) (list-takes t 0))))
      (if (and (!= m 0) (asks-collector?)) (collector-told t m))
      (if (= m 0) 0
        (!= (field-get m (loadv ROOTS R-NEWINDEX)) 0) (watched t)
        (asks-collector?) 0
        (numberless? m) (harmless-now m)
        (note-in-list m HARMLESS))))
;; # of a table with a metatable: one that is watched looks where its list ends.
(closed (border-of (t val))
  (if (list-says? t WATCHED) (rec go (n 0) (if (integer-get t (list-key n)) (go (+ n 1)) n)) (count-of t)))
(def (note-in-list (t val) bits) (do (list-made t) (let (l (list-of t)) (store4 l 12 (| (load4 l 12) bits))) 0))
(room ANY-NEWINDEX 8)
(def (newindex-used) (if (not (load8 ANY-NEWINDEX 0)) (do (store8 ANY-NEWINDEX 0 1) (all-turned))))
(room ANY-SHARED 8)
(def (shared-used) (if (not (load8 ANY-SHARED 0)) (do (store8 ANY-SHARED 0 1) (all-turned))))
(room ANY-PROTO-INDEX 8)
(def (proto-index-used) (if (not (load8 ANY-PROTO-INDEX 0)) (do (store8 ANY-PROTO-INDEX 0 1) (all-turned))))
(rare (js-proto-watch (m val))
  (if (numberless? m) (harmless-now m)
    (or (count-of m) (beyond? (list-of m))) (do (proto-index-used) 0)
    (note-in-list m HARMLESS)))
(closed (watched (t val)) (do (newindex-used) (note-in-list t (| BEYOND KEYS-AHEAD WATCHED)) (store4 (list-of t) 8 0) 0))
;; A metatable in use gets __newindex.
(rare (newindex-comes (m val))
  (do (newindex-used)
    (if (or (list-says? m HARMLESS) (asks-collector?)) (harmless-over m))))      ; where the collector is asked for something none is known to be harmless
(closed (harmless-over (m val))
  (do (list-made m) (let (l (list-of m)) (store4 l 12 (& (load4 l 12) (^ HARMLESS -1))))
      (collect 0) (watched-in m (load8 HEAP 56) (load8 HEAP 64)) (watched-in m (load8 HEAP 72) (load8 HEAP 80))))
(closed (watched-in (m val) p end)
  (if (< p end)
    (do (let (t (val p)) (if (and (= (raw-kind t) K-TABLE) (= (meta-of t) m) (not (list-says? t WATCHED))) (watched t)))
        (watched-in m (+ p (size-of (val p))) end))))

(closed (field-set (t val) (k val) (v val) slot)
  (let (l (layout-of t))
    (if (load8 l 80) (class-written l (slot-get slot) v))
    (if slot
      (if (and (= (load8 l 88) 0) (= (load8 l 72) -1))
        (do (store8 slot 0 v) 0)
        (let (p (slot-place t slot))
          (if (and (load8 l 88) (fixed? l p)) (no-longer-fixed t p v))
          (if (= (load8 l 72) -1) (store8 slot 0 v) (put-slot t p v)) 0))
      (and (= v 0) (not JS)) 0
      (walked-afar? t) (afar-put t k v)
      (if (own? l) (map-add t k v)
        (listed-too? l) (do (map-again t) (map-add t k v))
        (let (r (if (str? k) (layout-with l k) (val 0)))
          (if (= r 0) (do (own-layout t) (map-add t k v))
            (let (r (layout-behind l r)) (do (slots-for t (keys-count r)) (layout-set t r) (put-slot t (+ (added-at r) 1) v) (if (and JS (class-in t)) (class-grows t (keys-count l) r) 0)))))))))
;; The first spill needs only n slots. Subsequent growth doubles the block.
(closed (slots-for (t val) n)
  (let (word (layout-word t) out (out-in word)
        room (if out (block-room (loadv t FIRST-SLOT)) (room-in-layout t (known-as K-LAYOUT (val (& word LOW-48))))))
    (if (<= n room) 0
      out (do (kept-from t) (store8 t FIRST-SLOT (block-grown K-SLOTS t (loadv t FIRST-SLOT) (max n (+ room (max FIRST-ROOM (>> room 1)))))) 0)
      (let (to (allocate-wide K-SLOTS (grows-in t) 1 (+ 8 (* 8 n)) (+ 8 (* 8 room)))) (copy8-wide (+ (int to) 8) (+ (int t) FIRST-SLOT) room) (slots-out t to)))))
;; Once its first slot points outside, a table can shed the rest unless a list or numbers follow.
;; Leave a plain object so a walk before the next collection still lands on an object boundary.
(closed (slots-out (t val) (to val))
  (let (word (layout-word t))
    (if (not (out-in word))
      (let (l (layout-of t) keep (+ FIRST-SLOT 8) tail (- (size-of t) keep))
        (if (load4 l 20) (clear-bytes (+ (int t) FIRST-SLOT) (* 8 (keys-count l)))
          (> tail 0) (do (store4 t 2 keep) (store8 (+ (int t) keep) 0 (header K-BYTES PLAIN tail))))
        (store8 t 8 (+ word OUT))))
    (kept-from t) (store8 t FIRST-SLOT to) 0))
(closed (own-layout (t val)) (let (l (layout-of t) n (keys-count l) r (layout-copy l n (+ 4 (* 2 n)) 1)) (do (store4 r 12 n) (kept-from t) (layout-set t r) 0)))
(closed (map-add (t val) (k val) (v val))
  (let (l (layout-of t) n (keys-count l))
    (if (= n (block-room (keys-of l))) (do (map-again t) (if (u< (list-index k) (room-in-list (list-of t))) (do (at-set (list-of t) (+ (list-index k) 1) v) 0) (map-add t k v)))
      (do (if (int? k) (do (proto-grows (list-of t)) (goes-beyond t (>= (list-index k) 0))) (kept-from t)) (if (not (listed-too? l)) (slots-for t (+ n 1))) (store4 l 8 (+ n 1)) (key-put l n k) (nth-slot-set t n v) 0))))
;; Reserve space in a map, keeping only keys that have a value, those before the last name that stands at its home, and those that came from a shared layout
;; (word 12 says how many): others count on that.
(def (key-home? (k val) p) (and (str? k) (= (home-of k) p)))
;; Count past holes without scanning more list cells than the map could justify on its own.
(def PLACES-PER-KEY 6)
(def (list-occupancy (t val) keys)
  (let (list (list-of t) n (count-of t) stop (min (room-in-list list) (+ n (* PLACES-PER-KEY keys))))
    (rec go (i n have n) (if (< i stop) (go (+ i 1) (+ have (!= (at list (+ i 1)) 0))) have))))
;; Whole numbers that stand close enough move into the list first.
(closed (numbers-move (t val))
  (let (l (layout-of t) keys (keys-of l) many (fresh 1024) end (keys-count l))
    (do
      (clear-wide many 1024)
      (rec go (i 0) (if (< i end) (let (k (list-index (at keys i))) (do (if (and (>= k 0) (!= (nth-slot t i) 0)) (let (b (+ many (<< (bits-of k) 4))) (store8 b 0 (+ (load8 b 0) 1)) (store8 b 8 (max (load8 b 8) (+ k 1))))) (go (+ i 1))))))
      (let (room (rec go (b 0 have (list-occupancy t end) best 0)
                   (if (> b 40) best
                     (let (n (load8 (+ many (<< b 4)) 0) far (load8 (+ many (<< b 4)) 8) have (+ have n)) (go (+ b 1) have (if (and n (>= (* PLACES-PER-KEY have) far)) far best))))))
        (if room
          (do (if (> room (room-in-list (list-of t))) (list-set t (block-grown K-ARRAY t (list-of t) (+ 1 (max room (<< (room-in-list (list-of t)) 1))))))
              (goes-beyond t 1)
              (let (list (list-of t))
                (rec go (i 0)
                  (if (< i end)
                    (let (k (list-index (at keys i)) from (slot-at t (+ i 1)) v (loadv from 0))
                      (do (if (and (u< k (if JS room (room-in-list list))) v) (do (at-set list (+ k 1) v) (store8 from 0 0)))
                          (go (+ i 1))))))
                (if (and (< (count-of t) (room-in-list list)) (at list (+ (count-of t) 1)) (not (list-says? t WATCHED))) (list-takes t (count-of t))))) 0)))))
;; A field of an object in JavaScript may hold nothing and still be there: whoever takes one away takes its key out as well, and only then is it gone.
(def (key-stays? (keys val) i word) (or (!= word 0) (and JS (let (k (at keys i)) (and (!= k 0) (str? k))))))
(closed (key-goes (t val) (k val))
  (do (if (and (not (int? k)) (< (place-of (layout-of t) k) 0)) 0 (raw-set t k (val 0)))
      (if (or (int? k) (compact? t) (< (place-of (layout-of t) k) 0)) 0
        (let (l (layout-of t)) 
          (do (if (own? l) 0 (listed-too? l) (map-again t) (load8 l 80) (do (kept-from t) (layout-set t (layout-twin l))) (own-layout t))
              (let (l (layout-of t)) (at-set (keys-of l) (place-of l k) (val 0))) 0)))))
(closed (map-again (t val))
  (if (beyond? (list-of t)) (numbers-move t))
  (let (l (layout-of t) n (keys-count l) keys (keys-of l)
        shared (if (own? l) (added-at l) n)
        kept (rec go (i n) (if (and (> i shared) (not (key-home? (at keys (- i 1)) i))) (go (- i 1)) i))
        stay (if (listed-too? l) shared 0) live (rec go (i 0 c 0) (if (< i n) (go (+ i 1) (+ c (or (< i kept) (key-stays? keys i (int (nth-slot t i)))))) c))
        room (+ 4 (* 2 live)) r (new-layout 0 room 1) to (allocate-wide K-SLOTS (grows-in t) 1 (+ 8 (* 8 room)) (+ 8 (* 8 live))))
    (do
      (rec go (i 0 c 0)
        (if (= i n) (do (store4 r 8 c) (store4 r 12 shared) 0)
          (let (v (nth-slot t i))
            (if (not (or (< i kept) (key-stays? keys i (int v)))) (go (+ i 1) c)
              (do (if (at keys i) (key-put r c (at keys i))) (at-set to c (if (< i stay) (val 0) v)) (go (+ i 1) (+ c 1)))))))
      (if (listed-too? l)
        (do (store4 r 20 (| SLIM LISTED-TOO (more-behind l))) (kept-from t) (store8 r FAR-SLOTS to))
        (slots-out t to))
      (layout-set t r) 0)))

;; The keys in order: 0 .. count-1 are the list, then the places of the layout, then those of the table with what came from afar, which has the list. The next place from i on that has a value, or -1.
(closed (next-place (t val) i)
  (let (list (list-for t) n (list-places list))
    (let (j (if (< i n)
              (let (base (+ (int list) 16))
                (rec go (i i) (if (>= i n) -1 (or (typed? list) (!= (loadv (+ base (<< i 3)) 0) 0)) i (go (+ i 1)))))
              -1))
      (if (>= j 0) j
        (let (cnt (keys-count (layout-of t)))
          (rec go (k (max 0 (- i n)))
            (if (>= k cnt)
                (let (p (if (walked-afar? t) (next-afar t (max n (- i cnt))) -1)) (if (< p 0) -1 (+ p cnt)))
              (or (!= (nth-slot t k) 0) (if JS (js-holds-nothing? t k) 0)) (+ n k)
              (go (+ k 1)))))))))
(closed (place-key (t val) i) val (if (walked-afar? t) (place-afar t i 1) (let (n (listed t)) (if (< i n) (list-key i) (at (keys-of (layout-of t)) (- i n))))))
(closed (place-value (t val) i) val (if (walked-afar? t) (place-afar t i 0) (let (n (listed t)) (if (>= i n) (nth-slot t (- i n)) (typed? (list-of t)) (typed-get (list-of t) i) (at (list-of t) (+ i 1))))))
;; the place behind key k; -1 for a key that isn't there
(closed (place-after (t val) (k val))
  (if (= k 0) 0
    (let (i (list-index k) list (list-for t) n (list-places list))
      (if (and (u< i n) (or (not JS) (typed? list) (at list (+ i 1)) (u< i (load4 list 8)))) (+ i 1)
        (let (p (place-of (layout-of t) k)) (if (>= p 0) (+ n p 1)
            (walked-afar? t) (let (p (after-afar t k)) (if (> p n) (+ p (keys-count (layout-of t))) p))
            (u< i (room-in-list list)) (min (+ i 1) n) -1))))))   ; it was the last and is gone
(use "rt/weak.qc")
