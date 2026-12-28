;; TABLES: a list part and a layout.
;;
;; The list holds the values of the keys 1..count, and the last of them is never nil, so count is a border.
;; All other keys stand in the layout, which says at which place of `slots` the value of a key lies. Tables that got the same names of the
;; program as keys in the same order share one layout, so one comparison says where all their fields are. A table with other keys, or with many,
;; has a layout of its own: that is a hash with its keys in the order they came.
;; Shared layouts lie in the program's memory. They never move, and what one says of a key never changes: so mix can know it.
;; Those that go on from one another share keys and index as long as they are one line; a place from `count` on belongs to a later one.
(use "rt/str.qc")
;; table: header, count + identity * 2^32, layout, slots, list, metatable
(def (count-of (t val)) (load4 t 8))
(def (count-set (t val) n) (store4 t 8 n))
(def (layout-of (t val)) val (loadv t 16))
(def (slots-of (t val)) val (loadv t 24))
(def (list-of (t val)) val (loadv t 32))
(def (meta-of (t val)) val (loadv t 40))
(def (table? (v val)) (and (u< (- (int v) 1) LOW-48) (= (load1 v 0) K-TABLE)))
;; layout: header, count 4 and where its last key stands 4, mask of the index, own 4 and does a key stand elsewhere than at its home 4, keys, index (4 bytes each: place + 1), first one that goes on from it, next one beside it
(def (keys-count (l val)) (load4 l 8))
(def (added-at (l val)) (load4 l 12))
(def (own? (l val)) (load4 l 24))
(def (strays? (l val)) (load4 l 28))
(def (keys-of (l val)) val (loadv l 32))
(def (index-of (l val)) val (loadv l 40))
(def MOST-SHARED 128)
(def (at (b val) i) val (loadv (+ (int b) (<< i 3)) 8))
(def (at-set (b val) i (v val)) (store8 (+ (int b) (<< i 3)) 8 v))
(def R-EMPTY 0)
(def R-LAST-ID 8)
(def (room-for kind first bytes own) val (if own (object kind first bytes) (let (p (take bytes)) (do (store8 p 0 (header kind first bytes)) (val p)))))
(def (new-layout count room own) val
  (let (size (rec go (n (if own 8 16)) (if (< n (* 2 room)) (go (* 2 n)) n))
        keys (room-for K-VALS 1 (+ 8 (* 8 room)) own) index (room-for K-BYTES PLAIN (+ 8 (* 4 size)) own) l (room-for K-LAYOUT 4 64 own))
    (do (store8 l 8 count) (store8 l 16 (- size 1)) (store4 l 24 own) (store4 l 28 own) (store8 l 32 keys) (store8 l 40 index) l)))
(def (new-table) val (let (t (object K-TABLE 2 48)) (do (store8 t 16 (loadv ROOTS R-EMPTY)) t)))
(def (tables-start) (do (store8 ROOTS R-EMPTY (new-layout 0 4 0)) 0))

(def (hash-of (k val))
  (case (kind-of k)
    K-STR (str-hash k)
    (K-TABLE K-FN) (let (id (load4 k 12)) (scrambled (if id id (let (n (+ 1 (load8 ROOTS R-LAST-ID))) (do (store8 ROOTS R-LAST-ID n) (store4 k 12 n) n)))))
    K-INT (scrambled (load8 k 8))
    (scrambled (int k))))
;; Insertion and lookup have both hashed their keys before comparing them.
(def (same-key (a val) (b val))
  (if (= a b) 1
    (case (kind-of a)
      K-STR (if (str? b) (if (= (stored-hash a) (stored-hash b)) (str-same a b) 0) 0)
      K-INT (if (= (kind-of b) K-INT) (= (load8 a 8) (load8 b 8)) 0)
      0)))
(def (bucket (l val) h) (+ (int (index-of l)) (<< (& h (load8 l 16)) 2)))
(def (bucket-word (l val) h) (load4 (bucket l h) 8))
(def (place-of (l val) (k val))
  (let (h (hash-of k)) (probe-key l k h (bucket-word l h))))
;; A bucket filled by a later layout was empty when this layout was made.
(def (probe-key (l val) (k val) h p)
  (rec go (h h p p)
    (let (i (- p 1))
      (if (not (u< i (keys-count l))) -1
        (same-key (at (keys-of l) i) k) i
        (go (+ h 1) (bucket-word l (+ h 1)))))))
(def (key-put (l val) p (k val))
  (at-set (keys-of l) p k)
  (rec go (h (hash-of k))
    (let (b (bucket l h))
      (if (load4 b 8) (go (+ h 1)) (store4 b 8 (+ p 1))))))
;; a layout with the first n keys of l and room for more
(def (layout-copy (l val) n room own) val
  (let (r (new-layout n room own) from (keys-of l))
    (rec go (i 0) (if (< i n) (do (if (at from i) (key-put r i (at from i))) (go (+ i 1))) r))))

;; The shared layout behind l when k comes next; 0 if there is none and k is no name of the program, or if too many go on from l.
;; A name of the program stands there only once, so its address says enough.
(def (layout-with (l val) (k val)) val
  (let (n (keys-count l) name (lasts? k))
    (rec go (x (loadv l 48) many 0)
      (if (= x 0) (if (and name (< n MOST-SHARED) (< many MOST-SHARED)) (layout-new l k) x)
        (let (key (at (keys-of x) (added-at x))) (or (= key k) (and (not name) (same-key key k)))) x
        (go (loadv x 56) (+ many 1))))))
;; The key goes to its home if that is free and not far off, else behind the others.
(rare (layout-new (l val) (k val)) val
  (let (keys (keys-of l) n (keys-count l) h (- (home-of k) 1) p (if (or (< h 0) (> h (+ n 8)) (and (< h n) (!= (at keys h) 0))) n h) count (if (< p n) n (+ p 1))
        r (if (and (= (loadv l 48) 0) (>= p n) (<= count (block-room keys)))
            (let (r (room-for K-LAYOUT 4 64 0)) (do (store8 r 16 (load8 l 16)) (store8 r 32 keys) (store8 r 40 (index-of l)) r))
            (layout-copy l n (* 2 count) 0)))
    (do (store4 r 8 count) (store4 r 12 p) (store4 r 28 (or (strays? l) (!= p h))) (key-put r p k) (store8 r 56 (loadv l 48)) (store8 l 48 r) r)))

;; Tagged integers 1 through count are consecutive. All other keys fall outside the unsigned range.
(def (list-index (k val)) (- (int k) (int (int-word 1))))
(def (nonstring-get (t val) (k val)) val (list-get t (list-index k) k))
;; What stands at k, whose place in the list would be i.
(def (list-get (t val) i (k val)) val
  (if (u< i (count-of t)) (at (list-of t) i) (slot-get (missed-slot t k 0 0))))
;; Field slots are interior pointers. Read or update before any allocation can move the table.
(def (field-get (t val) (k val)) val
  (slot-get (field-slot t k)))
(def (slot-get slot) val (if slot (loadv slot 0) (val 0)))
(def (field-slot (t val) (k val))
  (if (str? k) (string-slot t k) (missed-slot t k 0 0)))
;; An empty bucket reads the odd header at word zero, which cannot match a string address.
;; A later layout may share these keys, so its words still need the count check.
;; What table T has under name K, if K stands at its home there; else nil.
(def (home-get (t val) (k val)) val
  (let (p (home-of k))
    (if (and p (table? t) (key-at? (layout-of t) k p)) (loadv (+ (int (slots-of t)) (<< p 3)) 0) (val 0))))
(def (string-slot (t val) (k val))
  (let (l (layout-of t) home (home-of k))
    (if (key-at? l k home) (+ (int (slots-of t)) (<< home 3))
      (and home (not (strays? l))) 0
      (let (h (stored-hash k) p (bucket-word l h))
        (if (key-at? l k p) (+ (int (slots-of t)) (<< p 3)) (missed-slot t k h p))))))
(def (key-at? (l val) (k val) p) (and (= (load8 (+ (int (keys-of l)) (<< p 3)) 0) k) (<= p (keys-count l))))
(rare (missed-slot (t val) (k val) h p)
  (let (l (layout-of t) i (if h (probe-key l k h p) (place-of l k)))
    (if (< i 0) 0 (+ (int (slots-of t)) 8 (<< i 3)))))

(def (raw-set (t val) (k val) (v val)) (list-set t (list-index k) k v))
(def (list-set (t val) i (k val) (v val))
  (let (n (count-of t))
    (if (u< i n) (do (at-set (list-of t) i v) (if (and (= v 0) (= i (- n 1))) (list-ends t i) 0))
      (list-beyond t i k v))))
(rare (list-beyond (t val) i (k val) (v val))
  (if (and (= i (count-of t)) (!= v 0)) (list-push t v) (field-set t k v (field-slot t k))))
(rare (list-ends (t val) n)
  (let (list (list-of t)) (rec go (n n) (if (and (> n 0) (= (at list (- n 1)) 0)) (go (- n 1)) (do (count-set t n) 0)))))
(def (block-grown (b val) room used) val
  (let (r (vals-block room)) (do (copy-bytes (+ (int b) 8) (+ (int r) 8) (* 8 used)) r)))
(def (list-push (t val) (v val))
  (let (n (count-of t))
    (do
      (if (= n (block-room (list-of t))) (do (store8 t 32 (block-grown (list-of t) (if n (* 2 n) 4) n)) 0) 0)
      (at-set (list-of t) n v)
      (count-set t (+ n 1))
      ;; the key may have stood among the fields, and the ones behind it still do
      (if (own? (layout-of t)) (list-takes t (+ n 1)) 0))))
(def (list-takes (t val) n)
  (let (l (layout-of t) old (place-of l (int-word n)) p (place-of l (int-word (+ n 1))))
    (do
      (if (>= old 0) (do (at-set (slots-of t) old (val 0)) 0) 0)
      (if (< p 0) 0
        (let (v (at (slots-of t) p)) (if (= v 0) 0 (do (at-set (slots-of t) p (val 0)) (list-push t v))))))))

(def (field-set (t val) (k val) (v val) slot)
  (let (l (layout-of t))
    (if slot (do (store8 slot 0 v) 0)
      (= v 0) 0
      (let (n (keys-count l))
        (if (own? l) (map-add t k v)
          (let (r (if (str? k) (layout-with l k) (val 0)))
            (if (= r 0) (do (own-layout t) (map-add t k v))
              (do (slots-for t (keys-count r)) (store8 t 16 r) (at-set (slots-of t) (added-at r) v) 0))))))))
(def (slots-for (t val) n)
  (let (room (block-room (slots-of t)))
    (if (<= n room) 0 (do (store8 t 24 (block-grown (slots-of t) (if (< n 4) 4 (< n (* 2 room)) (* 2 room) n) room)) 0))))
(def (own-layout (t val)) (let (l (layout-of t) n (keys-count l) r (layout-copy l n (+ 4 (* 2 n)) 1)) (do (store8 t 16 r) 0)))
(def (map-add (t val) (k val) (v val))
  (let (l (layout-of t) n (keys-count l))
    (if (= n (block-room (keys-of l))) (do (map-again t 0) (map-add t k v))
      (do (slots-for t (+ n 1)) (store4 l 8 (+ n 1)) (key-put l n k) (at-set (slots-of t) n v) 0))))
;; Reserve space in a map, keeping only keys that have a value.
(def (map-again (t val) minimum)
  (let (l (layout-of t) n (keys-count l) slots (slots-of t)
        live (rec go (i 0 c 0) (if (< i n) (go (+ i 1) (+ c (!= (at slots i) 0))) c))
        room (max minimum (+ 4 (* 2 live))) r (new-layout 0 room 1) to (vals-block room) keys (keys-of l))
    (do
      (rec go (i 0 c 0)
        (if (= i n) (do (store4 r 8 c) 0)
          (= (at slots i) 0) (go (+ i 1) c)
          (do (key-put r c (at keys i)) (at-set to c (at slots i)) (go (+ i 1) (+ c 1)))))
      (store8 t 16 r) (store8 t 24 to) 0)))

;; The keys in order: 0 .. count-1 are the list, then the places of the layout. The next place from i on that has a value, or -1.
(def (next-place (t val) i)
  (let (n (count-of t) list (list-of t) slots (slots-of t) end (+ n (keys-count (layout-of t))))
    (rec go (i i)
      (if (>= i end) -1
        (!= (if (< i n) (at list i) (at slots (- i n))) 0) i
        (go (+ i 1))))))
(def (place-key (t val) i) val (let (n (count-of t)) (if (< i n) (int-word (+ i 1)) (at (keys-of (layout-of t)) (- i n)))))
(def (place-value (t val) i) val (let (n (count-of t)) (if (< i n) (at (list-of t) i) (at (slots-of t) (- i n)))))
;; the place behind key k; -1 for a key that isn't there
(def (place-after (t val) (k val))
  (let (i (list-index k) n (count-of t))
    (if (= k 0) 0
      (u< i n) (+ i 1)
      (let (p (place-of (layout-of t) k)) (if (< p 0) -1 (+ n p 1))))))
