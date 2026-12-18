; Lua 5.4 value semantics, written in the DSL (decision 18). A later step lowers Lua source to
; these operations. Everything is `lua-`-prefixed.
;
; Representation
;   nil          ()                       (the empty list, falsy)
;   booleans     the symbols true / false
;   integers     Int terms (wrap on overflow, as Lua's int64)
;   floats       F64 terms (int op float = float; `/` and `^` always float)
;   strings      Bytes terms (hash-consed, so equal strings are the same term)
;   functions    DSL closures. Arguments are positional: (lua-call2 f a b) calls f as (f a b). A
;                fixed-parameter function is (fn (p1 p2) ...); a builtin or a vararg function is
;                (fn args ...) and takes all its arguments as the list `args`. (lua-apply f xs)
;                calls f with the values of a list. Results are ONE list: (f ...) -> results.
;   tables       (lua-table addr): addr is a kernel cell holding the header
;                  slot 0  array part: address of a cell (capacity = cell-len)
;                  slot 1  array length n: keys 1..n live at array[0..n-1]
;                  slot 2  hash part: address of a cell of 2*cap words (key, value per slot)
;                          or () before the first hash key
;                  slot 3  hash slots in use (keys present, tombstones included)
;                  slot 4  metatable: a table or ()
;                  slot 5  version: bumped by every hash-part write and every metatable change, so a
;                          cached lookup (lua-site-index) holds while it is unchanged
;                  slot 6  shape: an interned term that determines the hash cell's layout (its
;                          capacity, then one (claim parent index key) per fresh slot, in order).
;                          Two tables with the same shape hold a key at the same hash index, so a
;                          field site (lua-index-site) caches (shape, index) and reads the value
;                          word without probing. Only fresh slots claim: a tombstone revived, or a
;                          value overwritten, keeps the shape.
;                Invariants: array[n-1] is non-nil (or n = 0); the hash never holds a
;                non-nil integer key in 1..n+1. Keys are normalized first: a float with an
;                integral value becomes that integer (t[1.0] is t[1]). Hash slots are found by
;                term-id, so any term (number, string, boolean, table) is a key. A nil value
;                in the hash keeps its key as a tombstone until the next rehash.
;   errors       `lua-raise v` escapes to the nearest enclosing `reset` with the payload
;                (lua-error v), using `shift` without resuming. pcall turns it into (false v);
;                a lowered function re-escapes a payload it receives (lua-unwind), so it reaches
;                the pcall or the chunk's reset.
;
; Operations: lua-truthy lua-typename lua-tostr lua-tonum lua-add lua-sub lua-mul lua-div
; lua-idiv lua-mod lua-pow lua-unm lua-eq lua-lt lua-le lua-concat lua-len lua-new-table
; lua-rawget lua-rawset lua-index lua-setindex lua-call0..4 lua-apply lua-method0..3 (cached per site) lua-next lua-pairs-iter
; lua-metafield lua-raise lua-format lua-float-str.
; Globals (lua-globals): print io.write io.stdout tostring tonumber type assert error pcall
; xpcall select setmetatable getmetatable rawget rawset rawequal rawlen next pairs ipairs
; unpack table.unpack table.insert table.remove table.concat table.sort string.sub string.byte
; string.char string.format string.rep string.len math.floor math.sqrt math.abs math.max
; math.min math.huge math.pi math.fmod math.tointeger math.sin math.cos os.clock.

; ---- basic predicates and helpers -------------------------------------------------------

(define lua-truthy (fn (v) (if (nil? v) false (if (eq v false) false true))))
(define lua-table? (fn (v) (if (list? v) (if (nil? v) false (eq (item v 0) 'lua-table)) false)))
(rule! '(rule lua-table-test (lua-table? ?v)
  (let ((tv ?v)) (if (list? tv) (if (nil? tv) false (eq (item tv 0) 'lua-table)) false))))
(rule! '(rule lua-function-test (lua-function? ?v) (fn? ?v)))
(define lua-function? (fn (v) (fn? v)))
(define lua-num? (fn (v) (or (int? v) (f64? v))))
(define lua-max (fn (a b) (if (< a b) b a)))
(define lua-first (fn (rs) (if (nil? rs) () (item rs 0))))
(define lua-arg (fn (args i) (if (< i (len args)) (item args i) ())))
(define lua-tail (fn (args) (if (nil? args) () (rest args))))
; An error escapes as the payload (lua-error v). A function's results are never headed by the
; symbol lua-error, so a reset's value is either results or a payload; lua-unwind re-escapes payloads.
(define lua-raise (fn (v) (shift k (list 'lua-error v))))
(define lua-escape (fn (r) (shift k r)))
(define lua-error-payload? (fn (r) (if (list? r) (if (nil? r) false (eq (item r 0) 'lua-error)) false)))
(define lua-unwind (fn (r) (if (lua-error-payload? r) (lua-escape r) r)))

(define lua-typename (fn (v)
  (if (nil? v) "nil"
    (if (lua-num? v) "number"
      (if (bytes? v) "string"
        (if (or (eq v true) (eq v false)) "boolean"
          (if (lua-table? v) "table" "function")))))))

; ---- tables -----------------------------------------------------------------------------

; The chunk as a run: the run's input is the script, then its arguments (`run-input`). The global
; `arg` and the chunk's varargs are built from it when the program runs, not when it is lowered.
(define lua-run-chunk (fn (main)
  (let ((argv (run-input)) (t (lua-new-table)))
    (do (fold (fn (i x) (do (lua-rawset t i x) (+ i 1))) 0 argv)
        (lua-setindex lua-globals "arg" t)
        (reset (lua-apply main (rest argv)))))))
; Shapes: the layout of a table's hash part as a node of a transition tree. A node is a cell: word 0
; the slot of the key it claimed, word 1 that key, word 2 its first child (the node that claiming a
; key gives), word 3 its next sibling. Equal shapes are one node, so a site's shape check is an
; identity compare; a node is made once per (parent, key).
(define lua-shape-node (fn (i key sibling)
  (let ((s (alloc 4)))
    (do (store! s 0 i) (store! s 1 key) (store! s 2 ()) (store! s 3 sibling) s))))
(define lua-shape-find (fn (c key)
  (if (nil? c) ()
    (if (eq (load c 1) key) c (lua-shape-find (load c 3) key)))))
(define lua-shape-child (fn (s key i)
  (let ((hit (lua-shape-find (load s 2) key)))
    (if (nil? hit)
        (let ((c (lua-shape-node i key (load s 2))))
          (do (store! s 2 c) c))
        hit))))
(define lua-shape-root (lua-shape-node 0 () ()))
; The shape of a table with no hash part: the root's sibling word caches it (made once).
(define lua-shape-empty (fn () (let ((e (load lua-shape-root 3)))
  (if (nil? e) (let ((c (lua-shape-node 0 0 ()))) (do (store! lua-shape-root 3 c) c)) e))))
(define lua-new-table (fn () (lua-new-table-sized 0 0)))
; A table with room for na array items and nh hash keys up front: the array cell holds na, and the
; hash cell the smallest probe size that holds nh keys within the load limit (the size the
; incremental growth of lua-hinsert reaches, so a constructor's slots do not depend on its order of
; fields). A table with no hash keys has no hash cell (nil), as before.
(define lua-new-table-sized (fn (na nh)
  (let ((h (alloc 7)) (cap (if (eq nh 0) 0 (lua-presize 8 nh))))
    (do (store! h 0 (alloc na))
        (store! h 1 0)
        (store! h 2 (if (eq nh 0) () (alloc (* 2 cap))))
        (store! h 3 0)
        (store! h 4 ())
        (store! h 5 0)
        (store! h 6 (if (eq nh 0) (lua-shape-empty) (lua-shape-child lua-shape-root cap 0)))
        (list 'lua-table h)))))
(define lua-presize (fn (cap nh) (if (< (* 3 cap) (* 4 nh)) (lua-presize (* 2 cap) nh) cap)))

; Keys: integral floats become integers.
(define lua-or-int (fn (f) (let ((i (int f))) (if (nil? i) f i))))
(define lua-key (fn (k) (if (f64? k) (lua-or-int k) k)))

; Hash part. A cell of 2*cap words; the slot of key i is words 2i (key) and 2i+1 (value).
(define lua-hcap (fn (hc) (/ (cell-len hc) 2)))
(define lua-bump (fn (a) (store! a 5 (+ (load a 5) 1))))
; Store key at the probed slot p of its hash cell: a fresh slot takes the key (claim).
(define lua-put-at (fn (a p key v)
  (let ((hc (load a lua-hash-slot)) (i (probe-slot p)))
    (do (lua-bump a)
        (if (probe-found? p) () (do (lua-claim a i key) (store! hc (* 2 i) key)))
        (store! hc (+ (* 2 i) 1) v)))))
; Store into a hash cell that has room (no growth check).
(define lua-hput-raw (fn (a key v) (lua-put-at a (hash-find (load a lua-hash-slot) key) key v)))
; A fresh slot i takes key: the used count and the shape grow. The row (table-set) counts its own
; claims, so it records only the shape (lua-shape-claim).
(define lua-shape-claim (fn (a i key) (store! a lua-shape-slot (lua-shape-child (load a lua-shape-slot) key i))))
(define lua-claim (fn (a i key)
  (do (store! a 3 (+ (load a 3) 1))
      (lua-shape-claim a i key))))
(define lua-reinsert (fn (a old i cap)
  (if (eq i cap) ()
    (let ((k (load old (* 2 i))) (v (load old (+ (* 2 i) 1))))
      (do (if (or (nil? k) (nil? v)) () (lua-hput-raw a k v))
          (lua-reinsert a old (+ i 1) cap))))))
; A fresh hash cell of `cap` slots, holding the live entries of the old one.
(define lua-hrehash (fn (a cap)
  (let ((old (load a lua-hash-slot)) (fresh (alloc (* 2 cap))))
    (do (store! a 2 fresh)
        (store! a 3 0)
        (store! a lua-shape-slot (lua-shape-child lua-shape-root cap 0))
        (if (nil? old) () (lua-reinsert a old 0 (lua-hcap old)))
        ()))))
; Store under key of a hash part with a probe p (hash-find's packed word): an existing key is
; overwritten in its slot, a nil value under an absent key stores nothing, and any other absent key
; takes the probed slot (or a grown cell, which is probed again).
(define lua-hset (fn (a key v)
  (let ((hc (load a lua-hash-slot)))
    (if (nil? hc) (if (nil? v) () (lua-hinsert a key v))
      (let ((p (hash-find hc key)))
        (if (probe-found? p) (do (lua-bump a) (store! hc (+ (* 2 (probe-slot p)) 1) v))
          (if (nil? v) () (lua-hinsert-at a key v p))))))))
; Full when the used count (with the new key) passes 3/4 of the cell's capacity.
(define lua-full? (fn (a)
  (let ((hc (load a lua-hash-slot)))
    (< (* 3 (lua-hcap hc)) (* 4 (+ (load a 3) 1))))))
; A new key takes the probed slot p, or a grown cell's slot when the cell is full.
(define lua-hinsert-at (fn (a key v p)
  (if (lua-full? a) (lua-hinsert a key v) (lua-put-at a p key v))))
; A new key takes a fresh slot (growing the cell first when it is full or absent).
(define lua-hinsert (fn (a key v)
  (let ((hc (load a lua-hash-slot)))
    (if (nil? hc)
        (do (lua-hrehash a 8) (lua-hput-raw a key v))
        (if (lua-full? a)
            (do (lua-hrehash a (* 2 (lua-hcap hc))) (lua-hput-raw a key v))
            (lua-hput-raw a key v))))))

; Array part.
(define lua-copy (fn (src dst i n)
  (if (eq i n) () (do (store! dst i (load src i)) (lua-copy src dst (+ i 1) n)))))
(define lua-grow (fn (a)
  (let ((old (load a 0)) (fresh (alloc (lua-max 4 (* 2 (cell-len (load a 0)))))))
    (do (lua-copy old fresh 0 (load a 1))
        (store! a 0 fresh)))))
(define lua-push (fn (a v)
  (let ((n (load a 1)))
    (do (if (< (cell-len (load a 0)) (+ n 1)) (lua-grow a) ())
        (store! (load a 0) n v)
        (store! a 1 (+ n 1))))))
; Move key n+1 from the hash to the array while it is there.
(define lua-migrate (fn (a)
  (let ((v (table-get a (+ (load a 1) 1))))
    (if (nil? v) ()
      (do (lua-hset a (+ (load a 1) 1) ())
          (lua-push a v)
          (lua-migrate a))))))
(define lua-append (fn (a v) (do (lua-push a v) (lua-migrate a))))
(define lua-trim (fn (a n)
  (if (and (< 0 n) (nil? (load (load a 0) (- n 1))))
      (lua-trim a (- n 1))
      (store! a 1 n))))
; Set key i in 1..n. Clearing the last element shrinks the length past trailing nils.
(define lua-aset (fn (a i v)
  (if (and (nil? v) (eq i (load a 1)))
      (do (store! (load a 0) (- i 1) ()) (lua-trim a (- i 1)))
      (store! (load a 0) (- i 1) v))))

; A named field of a table constructor. A nil value still claims the key's slot (a tombstone), so
; the constructor's objects share one shape whichever of their fields are nil.
(define lua-init-field (fn (t k v)
  (if (nil? v)
      (if (nil? (table-get (item t 1) k)) (lua-hinsert (item t 1) k v) ())
      (lua-rawset t k v))))

(define lua-rawget (fn (t k) (table-get (item t 1) k)))
; A store takes table-set's word: stored (true), declined (nil: the slow path), or the packed probe
; of an absent hash key, which takes the slot there without probing again.
(define lua-rawset (fn (t k v)
  (let ((r (table-set (item t 1) k v)))
    (if (int? r) (lua-shape-claim (item t 1) (probe-slot r) (lua-key k))
      (if (nil? r) (lua-rawset-slow t k v) ())))))
(define lua-rawset-slow (fn (t k v)
  (let ((a (item t 1)) (key (lua-key k)))
    (if (nil? key) (lua-raise "table index is nil")
      (if (and (int? key) (and (< 0 key) (< key (+ (load a 1) 1))))
          (lua-aset a key v)
          (if (and (int? key) (eq key (+ (load a 1) 1)))
              (if (nil? v) () (lua-append a v))
              (lua-hset a key v)))))))

; The border: the array length (t[n] is non-nil and t[n+1] is nil by the invariants).
(define lua-len-raw (fn (t) (load (item t 1) 1)))

; Iteration by position: positions 0..n-1 are the array, n.. the hash slots.
; Returns (next-position key value), or () at the end.
(define lua-next-pos (fn (t p)
  (let ((a (item t 1)) (n (load (item t 1) 1)))
    (if (< p n)
        (if (nil? (load (load a 0) p)) (lua-next-pos t (+ p 1))
            (list (+ p 1) (+ p 1) (load (load a 0) p)))
        (let ((hc (load a lua-hash-slot)))
          (if (nil? hc) () (lua-hash-scan hc p (- p n) (lua-hcap hc))))))))
(define lua-hash-scan (fn (hc p q cap)
  (if (< q cap)
      (let ((k (load hc (* 2 q))) (v (load hc (+ (* 2 q) 1))))
        (if (or (nil? k) (nil? v)) (lua-hash-scan hc (+ p 1) (+ q 1) cap)
            (list (+ p 1) k v)))
      ())))
; The position just after key k (for next).
(define lua-after (fn (t k)
  (let ((a (item t 1)) (key (lua-key k)))
    (if (and (int? key) (and (< 0 key) (< key (+ (load a 1) 1))))
        key
        (+ (load a 1) (+ (probe-slot (hash-find (load a lua-hash-slot) key)) 1))))))
(define lua-next (fn (t k)
  (let ((r (lua-next-pos t (if (nil? k) 0 (lua-after t k)))))
    (if (nil? r) () (list (item r 1) (item r 2))))))
; pairs: a stateful iterator over one table, so a generic for is linear.
(define lua-pairs-iter (fn (t st)
  (fn args0 (let ((args (lua-args args0)))
    (let ((r (lua-next-pos t (load st 0))))
      (if (nil? r) ()
        (do (store! st 0 (item r 0))
            (list (item r 1) (item r 2)))))))))

; ---- metatables, indexing and calls -----------------------------------------------------

(define lua-metafield (fn (t name)
  (if (lua-table? t)
      (let ((mt (load (item t 1) 4)))
        (if (nil? mt) () (lua-rawget mt name)))
      ())))
(define lua-index-miss (fn (t k)
  (let ((h (lua-metafield t "__index")))
    (if (nil? h) ()
      (if (lua-function? h) (lua-first (lua-call2 h t k))
        (lua-index h k))))))
(define lua-index (fn (t k)
  (if (lua-table? t)
      (let ((v (lua-rawget t k)))
        (if (nil? v) (lua-index-miss t k) v))
      (if (bytes? t) (lua-rawget lua-string-lib k)
        (lua-raise "attempt to index a non-table value")))))
; The index of a value proven to be a table (see the lowering's `Ty::Table`): no table check.
(define lua-index-tab (fn (t k)
  (let ((v (lua-rawget t k)))
    (if (nil? v) (lua-index-miss t k) v))))
(define lua-newindex (fn (t k v h)
  (if (lua-function? h)
      (do (lua-call3 h t k v) ())
      (lua-setindex h k v))))
; An assignment without __newindex is a raw store (lua-rawset, through table-set).
(define lua-setindex (fn (t k v)
  (if (lua-table? t)
      (let ((h (lua-metafield t "__newindex")))
        (if (nil? h)
          (lua-rawset t k v)
          (if (nil? (lua-rawget t k)) (lua-newindex t k v h) (lua-rawset t k v))))
      (lua-raise "attempt to index a non-table value"))))
; Calls. A Lua function value is a closure: a fixed-parameter one, (fn (p1 ... pn) body), takes
; its arguments positionally; a variadic one or a builtin, (fn args body), takes all of them as
; the list `args`. A call passes its arguments positionally (lua-callK, and lua-methodK for
; obj:name(...)) when the callee takes that many or any; otherwise lua-apply spreads the list
; into the callee's arity, padding with nil or dropping extras. A multi-value tail uses lua-apply.
(define lua-call-meta (fn (f xs)
  (let ((h (lua-metafield f "__call")))
    (if (nil? h) (lua-raise "attempt to call a non-function value")
      (lua-apply h (cons f xs))))))
; Calls f with the first k items of xs as its arguments (missing items are nil). The arms are the
; positional arities a spread can take: a fixed callee takes its own count (at most four: longer
; parameter lists are variadic, see MAX_FIXED_PARAMS in lower/func.rs); a variadic callee takes all
; of xs. A variadic callee with more than four values gets the one argument (%spread xs), which
; lua-args (the first step of every variadic function) unpacks. No Lua value is such a list.
(define lua-spread (fn (f xs k)
  (if (eq k 0) (f)
  (if (eq k 1) (f (lua-arg xs 0))
  (if (eq k 2) (f (lua-arg xs 0) (lua-arg xs 1))
  (if (eq k 3) (f (lua-arg xs 0) (lua-arg xs 1) (lua-arg xs 2))
  (if (eq k 4) (f (lua-arg xs 0) (lua-arg xs 1) (lua-arg xs 2) (lua-arg xs 3))
  (f (list '%spread xs)))))))))
(define lua-spread-tag? (fn (v)
  (if (list? v) (if (nil? v) false (eq (item v 0) '%spread)) false)))
; The argument list of a variadic callee: its arguments, or the values of a %spread tag.
(define lua-args (fn (args)
  (if (eq (len args) 1)
      (let ((v (item args 0))) (if (lua-spread-tag? v) (item v 1) args))
      args)))
; f(...) with every value of the list xs as an argument.
(define lua-apply (fn (f xs)
  (if (fn? f)
      (let ((n (fn-arity f))) (lua-spread f xs (if (eq n -1) (len xs) n)))
      (lua-call-meta f xs))))
; A call with k positional arguments: the callee's arity is read once; a callee that takes k or
; any is called directly, another one gets its arguments spread (its arity is never -1 there).
(define lua-call0 (fn (f)
  (if (fn? f) (let ((n (fn-arity f))) (if (or (eq n 0) (eq n -1)) (f) (lua-spread f () n)))
      (lua-call-meta f ()))))
(define lua-call1 (fn (f a)
  (if (fn? f) (let ((n (fn-arity f))) (if (or (eq n 1) (eq n -1)) (f a) (lua-spread f (list a) n)))
      (lua-call-meta f (list a)))))
(define lua-call2 (fn (f a b)
  (if (fn? f) (let ((n (fn-arity f))) (if (or (eq n 2) (eq n -1)) (f a b) (lua-spread f (list a b) n)))
      (lua-call-meta f (list a b)))))
(define lua-call3 (fn (f a b c)
  (if (fn? f) (let ((n (fn-arity f))) (if (or (eq n 3) (eq n -1)) (f a b c) (lua-spread f (list a b c) n)))
      (lua-call-meta f (list a b c)))))
(define lua-call4 (fn (f a b c d)
  (if (fn? f) (let ((n (fn-arity f))) (if (or (eq n 4) (eq n -1)) (f a b c d) (lua-spread f (list a b c d) n)))
      (lua-call-meta f (list a b c d)))))
; Method lookup for obj:name(...) through a call site's cache. The chunk's cache cell holds, for
; call site s, eight entries of seven words at 58*s + 7*w: entry w is the one whose class c has
; term id = w (mod 8). An entry is the class c that a receiver's metatable indexes, then the tables
; the method was found through, each with its version at the fill: m (c's metatable) and h (m.__index),
; and the method v that h holds under the name. A method of c itself has m = h = c. A hit needs the
; receiver to lack the name in its own hash, and its metatable to index c (both read live: a
; metatable is often one per object), and every table of the entry to be unchanged since the fill.
; Every hash write and metatable change bumps the version, so a stale entry is never used; a miss
; refills the entry. Methods found deeper than two tables are not cached.
; A site's block is lua-site-stride words: the method ways (words 0..55), then the field entry
; (lua-site-field: the shape and the value offset of obj.name, see lua-index-site).
; The layout facts of a table and of its site blocks, each named once here:
(define lua-site-stride 58)
(define lua-way-words 7)
(define lua-way-mask 7)
(define lua-hash-slot 2)
(define lua-shape-slot 6)
(define lua-version-slot 5)
(define lua-site-field 56)
; The field entry's words: the guard (the table's shape) at lua-site-field, the value offset at
; lua-site-field + 1 (see rows::site_get). A hash cell holds a key at 2i and its value at 2i+1.
(define lua-site-layout (bor lua-shape-slot (shl lua-hash-slot 8)))
(define lua-site-field-of (fn (s) (+ (* lua-site-stride s) lua-site-field)))
(define lua-value-offset (fn (i) (+ 1 (* 2 i))))
(define lua-site-alloc (fn (n) (alloc (* lua-site-stride n))))
(define lua-way (fn (s c) (+ (* lua-site-stride s) (* lua-way-words (band (term-id c) lua-way-mask)))))
(define lua-ver (fn (t) (load (item t 1) 5)))
(define lua-site-index (fn (sites s o name)
  (if (lua-table? o)
      (let ((v (table-get (item o 1) name)))
        (if (nil? v) (lua-site-miss sites s o name) v))
      (lua-index o name))))
(define lua-site-miss (fn (sites s o name)
  (let ((mt (load (item o 1) 4)))
    (if (nil? mt) ()
      (let ((c (table-get (item mt 1) "__index")))
        (if (lua-table? c)
          (let ((w (lua-way s c)))
            (if (lua-site-valid? sites w c) (load sites (+ w 6))
                (lua-site-fill sites w c o name)))
          (lua-index-miss o name)))))))
(define lua-site-valid? (fn (sites w c)
  (and (eq c (load sites w))
    (and (eq (lua-ver c) (load sites (+ w 1)))
      (and (eq (lua-ver (load sites (+ w 2))) (load sites (+ w 3)))
        (eq (lua-ver (load sites (+ w 4))) (load sites (+ w 5))))))))
(define lua-site-fill (fn (sites w c o name)
  (let ((v (table-get (item c 1) name)))
    (if (nil? v) (lua-site-fill-up sites w c o name) (lua-site-store sites w c c c v)))))
(define lua-site-fill-up (fn (sites w c o name)
  (let ((m (load (item c 1) 4)))
    (if (nil? m) (lua-index-miss o name)
      (let ((h (table-get (item m 1) "__index")))
        (if (lua-table? h)
          (let ((v (table-get (item h 1) name)))
            (if (nil? v) (lua-index-miss o name) (lua-site-store sites w c m h v)))
          (lua-index-miss o name)))))))
(define lua-site-store (fn (sites w c m h v)
  (do (store! sites w c) (store! sites (+ w 1) (lua-ver c))
      (store! sites (+ w 2) m) (store! sites (+ w 3) (lua-ver m))
      (store! sites (+ w 4) h) (store! sites (+ w 5) (lua-ver h))
      (store! sites (+ w 6) v)
      v)))
; obj:name(...): the method is looked up once, and obj is its first argument.
(define lua-method-apply (fn (sites s o name xs) (lua-apply (lua-site-index sites s o name) (cons o xs))))
(define lua-method0 (fn (sites s o name) (lua-call1 (lua-site-index sites s o name) o)))
(define lua-method1 (fn (sites s o name a) (lua-call2 (lua-site-index sites s o name) o a)))
(define lua-method2 (fn (sites s o name a b) (lua-call3 (lua-site-index sites s o name) o a b)))
(define lua-method3 (fn (sites s o name a b c) (lua-call4 (lua-site-index sites s o name) o a b c)))

; ---- field sites: obj.name for a constant name ------------------------------------------
; Site s caches, in its field entry (lua-site-field-of s), the shape and value offset of the last
; table that had the name in its own hash part. A table of that shape holds the name at that index, so the
; value word is read directly (one eq on the shape). A nil value (absent or a tombstone) takes the
; full path, which also consults the metatable. A write to a present, non-nil field skips the
; __newindex check (Lua consults it only for absent keys), and so does a write to a tombstone of a
; table without a metatable; each bumps the version as any hash write does.
; The fast paths are single functions: each residual call costs more than the probe it saves.
; Caches the name's index if a's own hash part holds it (present or tombstone) under a's shape.
(define lua-fill-field (fn (sites s a name)
  (let ((hc (load a lua-hash-slot)))
    (if (nil? hc) ()
      (let ((p (hash-find hc name)))
        (if (probe-found? p)
          (do (store! sites (lua-site-field-of s) (load a lua-shape-slot))
              (store! sites (+ (lua-site-field-of s) 1) (lua-value-offset (probe-slot p))))
          ()))))))
; obj.name: the header's field entry answers a hit in one site-get; a nil is a miss, which takes
; the full path (it also consults the metatable).
(define lua-index-site (fn (sites s o name)
  (if (lua-table? o)
      (let ((v (site-get (item o 1) sites (lua-site-field-of s) lua-site-layout)))
        (if (nil? v) (lua-index-site-slow sites s o name) v))
      (lua-index o name))))
(define lua-index-site-slow (fn (sites s o name)
  (let ((v (lua-index o name)))
    (if (nil? v) v (do (lua-fill-field sites s (item o 1) name) v)))))
(define lua-setindex-site (fn (sites s o name v)
  (if (lua-table? o)
      (let ((a (item o 1)))
        (let ((j (if (eq (load a lua-shape-slot) (load sites (lua-site-field-of s))) (load sites (+ (lua-site-field-of s) 1)) ())))
          (if (and (not (nil? j)) (or (not (nil? (load (load a lua-hash-slot) j))) (nil? (load a 4))))
              (do (store! a lua-version-slot (+ (load a lua-version-slot) 1)) (store! (load a lua-hash-slot) j v))
              (do (lua-setindex o name v) (lua-fill-field sites s a name)))))
      (lua-setindex o name v))))

; ---- numbers ----------------------------------------------------------------------------

; Arithmetic coerces numeric strings, as Lua does.
(define lua-numeric (fn (n) (if (nil? n) (lua-raise "attempt to perform arithmetic on a non-number value") n)))
(define lua-tonum (fn (v)
  (if (lua-num? v) v
    (if (bytes? v) (lua-numeric (bytes->num v))
      (lua-raise "attempt to perform arithmetic on a non-number value")))))

; Int fast paths: small enough to unfold on a typed int argument even with no unfold budget.
(define lua-add (fn (a b) (if (int? a) (if (int? b) (+ a b) (lua-add-gen a b)) (lua-add-gen a b))))
(define lua-add-gen (fn (a b) (+ (lua-tonum a) (lua-tonum b))))
(define lua-sub (fn (a b) (if (int? a) (if (int? b) (- a b) (lua-sub-gen a b)) (lua-sub-gen a b))))
(define lua-sub-gen (fn (a b) (- (lua-tonum a) (lua-tonum b))))
(define lua-mul (fn (a b) (if (int? a) (if (int? b) (* a b) (lua-mul-gen a b)) (lua-mul-gen a b))))
(define lua-mul-gen (fn (a b) (* (lua-tonum a) (lua-tonum b))))
(define lua-div (fn (a b) (/ (f64 (lua-tonum a)) (f64 (lua-tonum b)))))
(define lua-pow (fn (a b) (pow (f64 (lua-tonum a)) (f64 (lua-tonum b)))))
(define lua-unm (fn (a)
  (let ((x (lua-tonum a))) (if (int? x) (- 0 x) (* -1.0 x)))))

; Floor division and modulo of integers: the quotient rounds toward minus infinity, and the
; remainder takes the sign of the divisor.
(define lua-floordiv (fn (x y)
  (let ((q (/ x y)) (r (rem x y)))
    (if (and (not (eq r 0)) (not (eq (< r 0) (< y 0)))) (- q 1) q))))
(define lua-intmod (fn (x y)
  (let ((r (rem x y)))
    (if (and (not (eq r 0)) (not (eq (< r 0) (< y 0)))) (+ r y) r))))
(define lua-idiv (fn (a b)
  (let ((x (lua-tonum a)) (y (lua-tonum b)))
    (if (and (int? x) (int? y))
        (if (eq y 0) (lua-raise "attempt to perform 'n//0'") (lua-floordiv x y))
        (floor (/ (f64 x) (f64 y)))))))
(define lua-mod (fn (a b)
  (let ((x (lua-tonum a)) (y (lua-tonum b)))
    (if (and (int? x) (int? y))
        (if (eq y 0) (lua-raise "attempt to perform 'n%%0'") (lua-intmod x y))
        (- (f64 x) (* (f64 y) (floor (/ (f64 x) (f64 y)))))))))

(define lua-cmp-meta (fn (a b name)
  (let ((h (lua-metafield-either a b name)))
    (if (nil? h) (lua-raise "attempt to compare values")
      (lua-truthy (lua-first (lua-call2 h a b)))))))
(define lua-metafield-either (fn (a b name)
  (let ((h (lua-metafield a name)))
    (if (nil? h) (lua-metafield b name) h))))
(define lua-eq-meta (fn (a b)
  (let ((h (lua-metafield-either a b "__eq")))
    (if (nil? h) false (lua-truthy (lua-first (lua-call2 h a b)))))))
(define lua-eq (fn (a b)
  (if (eq a b) true
    (if (and (lua-num? a) (lua-num? b)) (and (<= a b) (<= b a))
      (if (and (lua-table? a) (lua-table? b)) (lua-eq-meta a b) false)))))
(define lua-lt (fn (a b)
  (if (and (lua-num? a) (lua-num? b)) (< a b)
    (if (and (bytes? a) (bytes? b)) (bytes< a b)
      (lua-cmp-meta a b "__lt")))))
(define lua-le (fn (a b) (if (int? a) (if (int? b) (<= a b) (lua-le-gen a b)) (lua-le-gen a b))))
(define lua-le-gen (fn (a b)
  (if (and (lua-num? a) (lua-num? b)) (<= a b)
    (if (and (bytes? a) (bytes? b)) (or (bytes< a b) (eq a b))
      (lua-cmp-meta a b "__le")))))

; ---- number and string conversion -------------------------------------------------------

; Byte-level helpers over Bytes terms.
(define lua-find-byte (fn (s c i)
  (if (eq i (bytes-len s)) -1
    (if (eq (byte-at s i) c) i (lua-find-byte s c (+ i 1))))))
(define lua-has-byte (fn (s c) (not (eq (lua-find-byte s c 0) -1))))
(define lua-at (fn (s i) (if (< i (bytes-len s)) (byte-at s i) -1)))
(define lua-unsign (fn (s) (if (eq (byte-at s 0) 45) (bytes-slice s 1 (bytes-len s)) s)))
(define lua-trim-zeros (fn (s n)
  (let ((c (byte-at s (- n 1))))
    (if (eq c 48) (lua-trim-zeros s (- n 1))
      (if (eq c 46) (bytes-slice s 0 (- n 1)) (bytes-slice s 0 n))))))
(define lua-strip-zeros (fn (s)
  (if (lua-has-byte s 46) (lua-trim-zeros s (bytes-len s)) s)))

; The decimal exponent written after the 'e' of an exponent-form body.
; Rust writes a '-' only for negative exponents ("1e3", "1e-3").
(define lua-exp10 (fn (body)
  (let ((j (lua-find-byte body 101 0)))
    (let ((neg (eq (byte-at body (+ j 1)) 45)))
      (let ((digits (bytes->num (bytes-slice body (if neg (+ j 2) (+ j 1)) (bytes-len body)))))
        (if neg (- 0 digits) digits))))))
(define lua-pad-exp (fn (n) (if (< n 10) (bytes-concat "0" (num->bytes n)) (num->bytes n))))
(define lua-exp-form (fn (body xp sign)
  (let ((mant (lua-strip-zeros (bytes-slice body 0 (lua-find-byte body 101 0))))
        (ax (if (< xp 0) (- 0 xp) xp)))
    (bytes-concat sign (bytes-concat mant (bytes-concat (if (< xp 0) "e-" "e+") (lua-pad-exp ax)))))))
(define lua-fixed-form (fn (x xp sign p)
  (bytes-concat sign (lua-strip-zeros (lua-unsign (f64-fixed x (- (- p 1) xp)))))))
(define lua-fmt-body (fn (x body sign p)
  (let ((xp (lua-exp10 body)))
    (if (or (< xp -4) (not (< xp p)))
        (lua-exp-form body xp sign)
        (lua-fixed-form x xp sign p)))))
; C's %.<p>g of the float x (p >= 1).
(define lua-fmt-g (fn (x p)
  (let ((e (f64-exp x (- p 1))))
    (let ((sign (if (eq (byte-at e 0) 45) "-" "")) (body (lua-unsign e)))
      (if (eq (byte-at body 0) 78) (bytes-concat sign "nan")
        (if (eq (byte-at body 0) 105) (bytes-concat sign "inf")
          (lua-fmt-body x body sign p)))))))
; tostring of a float: %.14g, and a ".0" when the text would read back as an integer.
(define lua-float-str (fn (x)
  (let ((s (lua-fmt-g x 14)))
    (if (or (lua-has-byte s 46) (or (lua-has-byte s 101) (or (lua-has-byte s 110) (lua-has-byte s 105))))
        s
        (bytes-concat s ".0")))))

(define lua-addr-of (fn (v) (if (lua-table? v) (item v 1) (term-id v))))
(define lua-tostr-obj (fn (v)
  (let ((h (lua-metafield v "__tostring")))
    (if (nil? h)
        (bytes-concat (lua-typename v) (bytes-concat ": 0x" (num->bytes (lua-addr-of v))))
        (lua-first (lua-call1 h v))))))
(define lua-tostr (fn (v)
  (if (nil? v) "nil"
    (if (int? v) (num->bytes v)
      (if (f64? v) (lua-float-str v)
        (if (bytes? v) v
          (if (eq v true) "true"
            (if (eq v false) "false"
              (lua-tostr-obj v)))))))))
; For `..`: strings and numbers only.
(define lua-strof (fn (v)
  (if (bytes? v) v
    (if (lua-num? v) (lua-tostr v)
      (lua-raise "attempt to concatenate a non-string value")))))
(define lua-concat (fn (a b) (bytes-concat (lua-strof a) (lua-strof b))))
(define lua-len (fn (v)
  (if (bytes? v) (bytes-len v)
    (if (lua-table? v) (lua-len-raw v)
      (lua-raise "attempt to get length of a non-table value")))))

; ---- string.format ----------------------------------------------------------------------

(define lua-repeat-go (fn (piece n acc) (if (< n 1) acc (lua-repeat-go piece (- n 1) (bytes-concat acc piece)))))
(define lua-repeat (fn (piece n) (lua-repeat-go piece n "")))
(define lua-zeropad (fn (s missing)
  (if (eq (lua-at s 0) 45)
      (bytes-concat "-" (bytes-concat (lua-repeat "0" missing) (bytes-slice s 1 (bytes-len s))))
      (bytes-concat (lua-repeat "0" missing) s))))
; Pads s to width w. flag: 45 '-' left-justify, 48 '0' zero-fill after the sign, else spaces.
(define lua-pad (fn (s w flag)
  (let ((missing (- w (bytes-len s))))
    (if (< missing 1) s
      (if (eq flag 45) (bytes-concat s (lua-repeat " " missing))
        (if (eq flag 48) (lua-zeropad s missing)
          (bytes-concat (lua-repeat " " missing) s)))))))

(define lua-toint (fn (v)
  (let ((n (lua-tonum v)))
    (if (int? n) n
      (let ((i (int n))) (if (nil? i) (lua-raise "number has no integer representation") i))))))
(define lua-or-default (fn (n d) (if (< n 0) d n)))
(define lua-conv-str (fn (conv v prec)
  (if (or (eq conv 100) (eq conv 105)) (num->bytes (lua-toint v))
    (if (eq conv 102) (f64-fixed (f64 (lua-tonum v)) (lua-or-default prec 6))
      (if (eq conv 103) (lua-fmt-g (f64 (lua-tonum v)) (lua-or-default prec 6))
        (if (eq conv 115) (lua-tostr v)
          (if (eq conv 99) (byte->bytes (lua-toint v))
            (lua-raise "invalid conversion in string.format"))))))))
(define lua-fmt-loop (fn (fmt i args out)
  (if (eq i (bytes-len fmt)) out
    (if (eq (byte-at fmt i) 37)
        (lua-fmt-spec fmt (+ i 1) args out)
        (lua-fmt-loop fmt (+ i 1) args (bytes-concat out (bytes-slice fmt i (+ i 1))))))))
; A decimal number at i: (value next-index).
(define lua-digit? (fn (c) (if (< 47 c) (< c 58) false)))
(define lua-number-at (fn (s i acc)
  (let ((c (lua-at s i)))
    (if (lua-digit? c) (lua-number-at s (+ i 1) (+ (* acc 10) (- c 48)))
      (list acc i)))))
(define lua-prec-at (fn (fmt i)
  (if (eq (lua-at fmt i) 46) (lua-number-at fmt (+ i 1) 0) (list -1 i))))
(define lua-fmt-conv (fn (fmt conv w prec flag args next out)
  (if (eq conv 37) (lua-fmt-loop fmt next args (bytes-concat out "%"))
    (let ((piece (lua-pad (lua-conv-str conv (lua-arg args 0) prec) w flag)))
      (lua-fmt-loop fmt next (lua-tail args) (bytes-concat out piece))))))
(define lua-fmt-spec (fn (fmt i args out)
  (let ((c (lua-at fmt i)))
    (let ((flag (if (or (eq c 45) (eq c 48)) c 32)))
      (let ((w (lua-number-at fmt (if (eq flag 32) i (+ i 1)) 0)))
        (let ((pr (lua-prec-at fmt (item w 1))))
          (lua-fmt-conv fmt (lua-at fmt (item pr 1)) (item w 0) (item pr 0) flag args
                        (+ (item pr 1) 1) out)))))))
(define lua-format (fn (fmt args) (lua-fmt-loop fmt 0 args "")))

; ---- iteration helpers ------------------------------------------------------------------

(define lua-join (fn (args sep i acc)
  (if (eq i (len args)) acc
    (lua-join args sep (+ i 1)
      (bytes-concat (bytes-concat acc (if (eq i 0) "" sep)) (lua-tostr (item args i)))))))

; ---- sorting (in place, on the array part) ----------------------------------------------

(define lua-swap (fn (arr i j)
  (let ((x (load arr i)))
    (do (store! arr i (load arr j)) (store! arr j x)))))
(define lua-less (fn (lt x y)
  (if (nil? lt) (lua-truthy (lua-lt x y))
    (lua-truthy (lua-first (lua-call2 lt x y))))))
(define lua-pscan (fn (arr store j hi pivot lt)
  (if (< j hi)
      (if (lua-less lt (load arr j) pivot)
          (do (lua-swap arr store j) (lua-pscan arr (+ store 1) (+ j 1) hi pivot lt))
          (lua-pscan arr store (+ j 1) hi pivot lt))
      (do (lua-swap arr store hi) store))))
(define lua-partition (fn (arr lo hi lt)
  (let ((mid (+ lo (/ (- hi lo) 2))))
    (do (lua-swap arr mid hi)
        (lua-pscan arr lo lo hi (load arr hi) lt)))))
(define lua-sort-range (fn (arr lo hi lt)
  (if (< lo hi)
      (let ((p (lua-partition arr lo hi lt)))
        (do (lua-sort-range arr lo (- p 1) lt)
            (lua-sort-range arr (+ p 1) hi lt)))
      ())))

; ---- builtins: each takes its arguments as one list and returns a list of results --------

(define lua-print (fn args0 (let ((args (lua-args args0)))
  (do (out! (lua-join args "\t" 0 ""))
      (out! "\n")
      ()))))
(define lua-io-write (fn args0 (let ((args (lua-args args0))) (do (out! (lua-join args "" 0 "")) ()))))
(define lua-stdout-write (fn args0 (let ((args (lua-args args0))) (do (out! (lua-join args "" 1 "")) ()))))
(define lua-type-fn (fn args0 (let ((args (lua-args args0))) (list (lua-typename (lua-arg args 0))))))
(define lua-tostring-fn (fn args0 (let ((args (lua-args args0))) (list (lua-tostr (lua-arg args 0))))))
(define lua-tonumber-fn (fn args0 (let ((args (lua-args args0)))
  (let ((v (lua-arg args 0)))
    (list (if (lua-num? v) v (if (bytes? v) (bytes->num v) ())))))))
(define lua-assert (fn args0 (let ((args (lua-args args0)))
  (if (lua-truthy (lua-arg args 0)) args
    (lua-raise (if (< 1 (len args)) (lua-arg args 1) "assertion failed!"))))))
(define lua-error-fn (fn args0 (let ((args (lua-args args0))) (lua-raise (lua-arg args 0)))))
(define lua-pcall (fn args0 (let ((args (lua-args args0)))
  (let ((r (reset (cons true (lua-apply (lua-arg args 0) (lua-tail args))))))
    (if (lua-error-payload? r) (list false (item r 1)) r)))))
(define lua-xpcall (fn args0 (let ((args (lua-args args0)))
  (let ((r (lua-apply lua-pcall (cons (lua-arg args 0) (lua-tail (lua-tail args))))))
    (if (lua-truthy (lua-arg r 0)) r
      (list false (lua-first (lua-call1 (lua-arg args 1) (lua-arg r 1)))))))))
(define lua-drop (fn (xs i)
  (if (< i (len xs)) (slice xs (lua-max i 0) (len xs)) ())))
(define lua-select (fn args0 (let ((args (lua-args args0)))
  (let ((n (lua-arg args 0)) (xs (lua-tail args)))
    (if (eq n "#") (list (len xs))
      (lua-drop xs (if (< n 0) (+ (len xs) n) (- n 1))))))))
(define lua-rawget-fn (fn args0 (let ((args (lua-args args0))) (list (lua-rawget (lua-arg args 0) (lua-arg args 1))))))
(define lua-rawset-fn (fn args0 (let ((args (lua-args args0)))
  (do (lua-rawset (lua-arg args 0) (lua-arg args 1) (lua-arg args 2))
      (list (lua-arg args 0))))))
(define lua-rawequal (fn args0 (let ((args (lua-args args0)))
  (let ((a (lua-arg args 0)) (b (lua-arg args 1)))
    (list (if (and (lua-table? a) (lua-table? b)) (eq a b) (lua-eq a b)))))))
(define lua-rawlen (fn args0 (let ((args (lua-args args0))) (list (lua-len (lua-arg args 0))))))
(define lua-setmetatable (fn args0 (let ((args (lua-args args0)))
  (let ((t (lua-arg args 0)))
    (do (store! (item t 1) 4 (lua-arg args 1))
        (lua-bump (item t 1))
        (list t))))))
(define lua-getmetatable (fn args0 (let ((args (lua-args args0)))
  (let ((t (lua-arg args 0)))
    (list (if (lua-table? t) (load (item t 1) 4) ()))))))
(define lua-next-fn (fn args0 (let ((args (lua-args args0)))
  (let ((r (lua-next (lua-arg args 0) (lua-arg args 1))))
    (if (nil? r) (list ()) r)))))
(define lua-pairs (fn args0 (let ((args (lua-args args0)))
  (let ((t (lua-arg args 0)) (st (alloc 1)))
    (do (store! st 0 0)
        (list (lua-pairs-iter t st) t ()))))))
(define lua-ipairs-step (fn args0 (let ((args (lua-args args0)))
  (let ((t (lua-arg args 0)) (i (+ (lua-arg args 1) 1)))
    (let ((v (lua-index t i)))
      (if (nil? v) (list ()) (list i v)))))))
(define lua-ipairs (fn args0 (let ((args (lua-args args0))) (list lua-ipairs-step (lua-arg args 0) 0))))

; Elements i..j as a list of results.
(define lua-range-go (fn (t i j acc)
  (if (< j i) acc (lua-range-go t i (- j 1) (cons (lua-rawget t j) acc)))))
(define lua-range (fn (t i j)
  (let ((n (lua-len-raw t)))
    (if (and (< 0 i) (and (< j (+ n 1)) (< i (+ j 1))))
        (cell->list (load (item t 1) 0) (- i 1) j)
        (lua-range-go t i j ())))))
(define lua-unpack (fn args0 (let ((args (lua-args args0)))
  (let ((t (lua-arg args 0)))
    (let ((i (if (nil? (lua-arg args 1)) 1 (lua-arg args 1))))
      (let ((j (if (nil? (lua-arg args 2)) (lua-len t) (lua-arg args 2))))
        (lua-range t i j)))))))

(define lua-shift-up (fn (t i n)
  (if (< n i) ()
    (do (lua-rawset t (+ n 1) (lua-rawget t n))
        (lua-shift-up t i (- n 1))))))
(define lua-shift-down (fn (t i n)
  (if (< i n)
      (do (lua-rawset t i (lua-rawget t (+ i 1)))
          (lua-shift-down t (+ i 1) n))
      (lua-rawset t n ()))))
(define lua-tinsert (fn args0 (let ((args (lua-args args0)))
  (let ((t (lua-arg args 0)))
    (if (< (len args) 3)
        (do (lua-rawset t (+ (lua-len t) 1) (lua-arg args 1)) ())
        (do (lua-shift-up t (lua-arg args 1) (lua-len t))
            (lua-rawset t (lua-arg args 1) (lua-arg args 2))
            ()))))))
(define lua-tremove (fn args0 (let ((args (lua-args args0)))
  (let ((t (lua-arg args 0)) (n (lua-len (lua-arg args 0))))
    (if (eq n 0) (list ())
      (let ((pos (if (nil? (lua-arg args 1)) n (lua-arg args 1))))
        (let ((v (lua-rawget t pos)))
          (do (lua-shift-down t pos n)
              (list v)))))))))
(define lua-tconcat-go (fn (t sep i j acc)
  (if (< j i) acc
    (lua-tconcat-go t sep (+ i 1) j
      (bytes-concat (bytes-concat acc (lua-strof (lua-rawget t i))) (if (< i j) sep ""))))))
(define lua-tconcat (fn args0 (let ((args (lua-args args0)))
  (let ((t (lua-arg args 0)))
    (let ((sep (if (nil? (lua-arg args 1)) "" (lua-arg args 1))))
      (let ((i (if (nil? (lua-arg args 2)) 1 (lua-arg args 2))))
        (let ((j (if (nil? (lua-arg args 3)) (lua-len t) (lua-arg args 3))))
          (list (lua-tconcat-go t sep i j "")))))))))
(define lua-tsort (fn args0 (let ((args (lua-args args0)))
  (let ((t (lua-arg args 0)) (n (lua-len (lua-arg args 0))))
    (do (if (< 1 n) (lua-sort-range (load (item t 1) 0) 0 (- n 1) (lua-arg args 1)) ())
        ())))))

; string: indices are 1-based and may be negative (counted from the end).
(define lua-sarg (fn (args i) (lua-tostr (lua-arg args i))))
(define lua-optint (fn (args i d) (if (nil? (lua-arg args i)) d (lua-arg args i))))
(define lua-start (fn (i n) (if (< i 0) (lua-max 1 (+ (+ n i) 1)) (lua-max i 1))))
(define lua-end (fn (j n) (if (< j 0) (+ (+ n j) 1) (if (< n j) n j))))
(define lua-sub-fn (fn args0 (let ((args (lua-args args0)))
  (let ((s (lua-sarg args 0)))
    (let ((i (lua-start (lua-optint args 1 1) (bytes-len s))))
      (let ((j (lua-end (lua-optint args 2 -1) (bytes-len s))))
        (list (if (< j i) "" (bytes-slice s (- i 1) j)))))))))
(define lua-byte-list (fn (s i j acc)
  (if (< j i) acc (lua-byte-list s i (- j 1) (cons (byte-at s (- j 1)) acc)))))
(define lua-byte-fn (fn args0 (let ((args (lua-args args0)))
  (let ((s (lua-sarg args 0)))
    (let ((i (lua-start (lua-optint args 1 1) (bytes-len s))))
      (let ((j (lua-end (lua-optint args 2 i) (bytes-len s))))
        (lua-byte-list s i j ())))))))
(define lua-chars (fn (args i acc)
  (if (eq i (len args)) acc
    (lua-chars args (+ i 1) (bytes-concat acc (byte->bytes (lua-toint (item args i))))))))
(define lua-char-fn (fn args0 (let ((args (lua-args args0))) (list (lua-chars args 0 "")))))
(define lua-format-fn (fn args0 (let ((args (lua-args args0))) (list (lua-format (lua-sarg args 0) (lua-tail args))))))
(define lua-rep-fn (fn args0 (let ((args (lua-args args0)))
  (let ((s (lua-sarg args 0)) (n (lua-toint (lua-arg args 1))))
    (let ((sep (if (nil? (lua-arg args 2)) "" (lua-sarg args 2))))
      (list (lua-rep-go s sep n "")))))))
(define lua-rep-go (fn (s sep n acc)
  (if (< n 1) acc
    (lua-rep-go s sep (- n 1) (bytes-concat (bytes-concat acc s) (if (< 1 n) sep ""))))))
(define lua-strlen (fn args0 (let ((args (lua-args args0))) (list (bytes-len (lua-sarg args 0))))))

(define lua-floor (fn (x) (if (int? x) x (lua-or-int (floor (f64 (lua-tonum x)))))))
(define lua-floor-fn (fn args0 (let ((args (lua-args args0))) (list (lua-floor (lua-arg args 0))))))
(define lua-sqrt-fn (fn args0 (let ((args (lua-args args0))) (list (sqrt (f64 (lua-tonum (lua-arg args 0))))))))
(define lua-abs (fn (x)
  (if (int? x) (if (< x 0) (- 0 x) x) (if (< x 0.0) (* -1.0 x) x))))
(define lua-abs-fn (fn args0 (let ((args (lua-args args0))) (list (lua-abs (lua-tonum (lua-arg args 0)))))))
(define lua-best (fn (args i best biggest)
  (if (eq i (len args)) best
    (let ((x (item args i)))
      (lua-best args (+ i 1)
                (if (if biggest (lua-lt best x) (lua-lt x best)) x best)
                biggest)))))
(define lua-max-fn (fn args0 (let ((args (lua-args args0))) (list (lua-best args 1 (lua-tonum (lua-arg args 0)) true)))))
(define lua-min-fn (fn args0 (let ((args (lua-args args0))) (list (lua-best args 1 (lua-tonum (lua-arg args 0)) false)))))
(define lua-trunc (fn (x) (if (< x 0.0) (- 0.0 (floor (- 0.0 x))) (floor x))))
(define lua-fmod-fn (fn args0 (let ((args (lua-args args0)))
  (let ((a (lua-tonum (lua-arg args 0))) (b (lua-tonum (lua-arg args 1))))
    (list (if (and (int? a) (int? b))
              (if (eq b 0) (lua-raise "bad argument #2 to 'fmod' (zero)") (rem a b))
              (- (f64 a) (* (f64 b) (lua-trunc (/ (f64 a) (f64 b)))))))))))
(define lua-tointeger-fn (fn args0 (let ((args (lua-args args0)))
  (let ((x (lua-arg args 0)))
    (list (if (int? x) x (if (f64? x) (int x) ())))))))
(define lua-sin-fn (fn args0 (let ((args (lua-args args0))) (list (sin (f64 (lua-tonum (lua-arg args 0))))))))
(define lua-cos-fn (fn args0 (let ((args (lua-args args0))) (list (cos (f64 (lua-tonum (lua-arg args 0))))))))
(define lua-clock-fn (fn args0 (let ((args (lua-args args0))) (list 0.0))))

; ---- bitwise operators (integers; floats with an integral value convert) ---------------

(define lua-band (fn (a b) (band (lua-toint a) (lua-toint b))))
(define lua-bor (fn (a b) (bor (lua-toint a) (lua-toint b))))
(define lua-bxor (fn (a b) (bxor (lua-toint a) (lua-toint b))))
(define lua-bnot (fn (a) (bxor (lua-toint a) -1)))
; Logical right shift by n in 1..63: the kernel's shr keeps the sign bit.
(define lua-ushr (fn (x n)
  (if (< x 0) (band (shr x n) (- (shl 1 (- 64 n)) 1)) (shr x n))))
; Shifts by n bits (negative n shifts the other way); a shift of 64 or more gives 0.
(define lua-shift-int (fn (x n)
  (if (or (< 63 n) (< n -63)) 0
    (if (eq n 0) x
      (if (< n 0) (lua-ushr x (- 0 n)) (shl x n))))))
(define lua-shl (fn (a b) (lua-shift-int (lua-toint a) (lua-toint b))))
(define lua-shr (fn (a b) (lua-shift-int (lua-toint a) (- 0 (lua-toint b)))))

; ---- loops and table constructors, as the lowering calls them --------------------------

; Stores the values of a list into t from key i on (positional fields, multi-expansion).
(define lua-setlist (fn (t i xs)
  (if (nil? xs) () (do (lua-rawset t i (first xs)) (lua-setlist t (+ i 1) (rest xs))))))

(define lua-ceil (fn (x) (- 0.0 (floor (- 0.0 x)))))
; The integer limit of an integer loop: a float limit is floored (ceiled when stepping down);
; one outside the integer range clamps to the nearest integer.
(define lua-for-ilimit (fn (limit step)
  (if (int? limit) limit
    (let ((i (int (if (< step 0) (lua-ceil limit) (floor limit)))))
      (if (nil? i) (if (< 0.0 limit) 9223372036854775807 -9223372036854775807) i)))))
; Number of steps after the first, as Lua 5.4 counts it: the unsigned (lim - start) / step for a
; loop that runs at all. The difference wraps in 64 bits, so a range wider than an int still
; counts exactly; the common case (a non-negative difference) is one division.
(define lua-for-count (fn (start lim step)
  (let ((u (if (< 0 step) (- lim start) (- start lim))) (s (if (< 0 step) step (- 0 step))))
    (if (<= 0 u) (/ u s) (lua-udiv u s)))))
; The unsigned quotient of a negative wrapped difference u (2^63 or more) by s, a positive int
; (or -2^63, which is 2^63 unsigned: the top bit). shr is arithmetic, so the high bit is shifted
; out by hand. A quotient of 2^63 or more wraps negative; such a loop runs for centuries, so it
; is capped at the largest int, which counts the same iterations as far as any program can see.
(define lua-udiv (fn (u s)
  (if (< s 0) (band (shr u 63) 1)
    (let ((half (band (shr u 1) 9223372036854775807)))
      (let ((qh (/ half s)))
        (let ((r2 (+ (* 2 (- half (* qh s))) (band u 1))))
          (lua-cap-count (if (<= s r2) (+ (* 2 qh) 1) (* 2 qh)))))))))
(define lua-cap-count (fn (q) (if (< q 0) 9223372036854775807 q)))
(define lua-for-int-go (fn (body i left step)
  (do (body i)
      (if (< left 1) () (lua-for-int-go body (+ i step) (- left 1) step)))))
(define lua-for-int (fn (start limit step body)
  (if (lua-eq step 0) (lua-raise "'for' step is zero")
    (let ((lim (lua-for-ilimit limit step)))
      (if (if (< 0 step) (< lim start) (< start lim)) ()
        (lua-for-int-go body start (lua-for-count start lim step) step))))))
(define lua-for-float-go (fn (body i lim st)
  (if (if (< 0.0 st) (<= i lim) (<= lim i))
      (do (body i) (lua-for-float-go body (+ i st) lim st))
      ())))
(define lua-for-float (fn (start limit step body)
  (if (lua-eq step 0) (lua-raise "'for' step is zero")
    (lua-for-float-go body (f64 start) (f64 limit) (f64 step)))))
; Loop state is a list: a loop body is a DSL function of the control value (and of the
; iterator's results, for generic for) and the state list; it returns the new state. A driver
; returns the final state, which is the state it was given when the loop does not run.
(define lua-for-int-go (fn (body i left step st)
  (let ((next (body i st)))
    (if (< left 1) next (lua-for-int-go body (+ i step) (- left 1) step next)))))
(define lua-for-int (fn (start limit step body st)
  (if (lua-eq step 0) (lua-raise "'for' step is zero")
    (let ((lim (lua-for-ilimit limit step)))
      (if (if (< 0 step) (< lim start) (< start lim)) st
        (lua-for-int-go body start (lua-for-count start lim step) step st))))))
(define lua-for-float-go (fn (body i lim stp st)
  (if (if (< 0.0 stp) (<= i lim) (<= lim i))
      (let ((next (body i st))) (lua-for-float-go body (+ i stp) lim stp next))
      st)))
(define lua-for-float (fn (start limit step body st)
  (if (lua-eq step 0) (lua-raise "'for' step is zero")
    (lua-for-float-go body (f64 start) (f64 limit) (f64 step) st))))
; Lua 5.4 numeric for: the loop's state is threaded through the body, which the driver calls
; once per iteration with the control value.
(define lua-for-num (fn (start limit step body st)
  (if (not (lua-num? start)) (lua-raise "'for' initial value must be a number")
  (if (not (lua-num? limit)) (lua-raise "'for' limit must be a number")
  (if (not (lua-num? step)) (lua-raise "'for' step must be a number")
  (if (and (int? start) (int? step))
      (lua-for-int start limit step body st)
      (lua-for-float start limit step body st)))))))
; Numeric for, as the lowering runs it (lowering/loops.rs): the loop is a step closure that recurs
; through itself with (i left lim step state...). The entry (lowering's for_entry) tests the start
; and the step with int? and enters the int loop (int i, int count `left`, int limit) or the float
; loop (float i, limit and step; left is 0 and unused). An int-typed entry is what lets the
; partial evaluator fold the step's int? tests and type its arithmetic as int.
(define lua-for-check (fn (start limit step)
  (if (not (lua-num? start)) (lua-raise "'for' initial value must be a number")
  (if (not (lua-num? limit)) (lua-raise "'for' limit must be a number")
  (if (not (lua-num? step)) (lua-raise "'for' step must be a number")
  (if (lua-eq step 0) (lua-raise "'for' step is zero") ()))))))
(define lua-for-int-left (fn (start limit step)
  (let ((lim (lua-for-ilimit limit step)))
    (if (if (< 0 step) (< lim start) (< start lim)) -1 (lua-for-count start lim step)))))
(define lua-for-more? (fn (i left lim step)
  (if (int? i) (<= 0 left) (if (< 0.0 step) (<= i lim) (<= lim i)))))

; Lua generic for: body is a DSL function of the iterator's result list and the state.
(define lua-for-in (fn (f s ctl body st)
  (let ((r (lua-call2 f s ctl)))
    (if (nil? (lua-first r)) st
      (let ((next (body r st))) (lua-for-in f s (lua-first r) body next))))))
; The result of a loop that exits normally or by break is (done . state). Any other value that
; reaches a loop's reset (a return's results, an error payload) escapes.
(define lua-loop-done? (fn (r) (if (list? r) (if (nil? r) false (eq (item r 0) 'done)) false)))

; ---- the globals ------------------------------------------------------------------------

(define lua-globals (lua-new-table))
(define lua-string-lib (lua-new-table))
(define lua-math-lib (lua-new-table))
(define lua-table-lib (lua-new-table))
(define lua-io-lib (lua-new-table))
(define lua-io-stdout (lua-new-table))
(define lua-os-lib (lua-new-table))

(lua-rawset lua-io-stdout "write" lua-stdout-write)
(lua-rawset lua-io-lib "write" lua-io-write)
(lua-rawset lua-io-lib "stdout" lua-io-stdout)

(lua-rawset lua-string-lib "sub" lua-sub-fn)
(lua-rawset lua-string-lib "byte" lua-byte-fn)
(lua-rawset lua-string-lib "char" lua-char-fn)
(lua-rawset lua-string-lib "format" lua-format-fn)
(lua-rawset lua-string-lib "rep" lua-rep-fn)
(lua-rawset lua-string-lib "len" lua-strlen)

(lua-rawset lua-math-lib "floor" lua-floor-fn)
(lua-rawset lua-math-lib "sqrt" lua-sqrt-fn)
(lua-rawset lua-math-lib "abs" lua-abs-fn)
(lua-rawset lua-math-lib "max" lua-max-fn)
(lua-rawset lua-math-lib "min" lua-min-fn)
(lua-rawset lua-math-lib "fmod" lua-fmod-fn)
(lua-rawset lua-math-lib "tointeger" lua-tointeger-fn)
(lua-rawset lua-math-lib "sin" lua-sin-fn)
(lua-rawset lua-math-lib "cos" lua-cos-fn)
(lua-rawset lua-math-lib "huge" (/ 1.0 0.0))
(lua-rawset lua-math-lib "pi" 3.141592653589793)

(lua-rawset lua-table-lib "insert" lua-tinsert)
(lua-rawset lua-table-lib "remove" lua-tremove)
(lua-rawset lua-table-lib "concat" lua-tconcat)
(lua-rawset lua-table-lib "sort" lua-tsort)
(lua-rawset lua-table-lib "unpack" lua-unpack)

(lua-rawset lua-os-lib "clock" lua-clock-fn)

(lua-rawset lua-globals "_G" lua-globals)
(lua-rawset lua-globals "_VERSION" "Lua 5.4")
(lua-rawset lua-globals "print" lua-print)
(lua-rawset lua-globals "io" lua-io-lib)
(lua-rawset lua-globals "tostring" lua-tostring-fn)
(lua-rawset lua-globals "tonumber" lua-tonumber-fn)
(lua-rawset lua-globals "type" lua-type-fn)
(lua-rawset lua-globals "assert" lua-assert)
(lua-rawset lua-globals "error" lua-error-fn)
(lua-rawset lua-globals "pcall" lua-pcall)
(lua-rawset lua-globals "xpcall" lua-xpcall)
(lua-rawset lua-globals "select" lua-select)
(lua-rawset lua-globals "setmetatable" lua-setmetatable)
(lua-rawset lua-globals "getmetatable" lua-getmetatable)
(lua-rawset lua-globals "rawget" lua-rawget-fn)
(lua-rawset lua-globals "rawset" lua-rawset-fn)
(lua-rawset lua-globals "rawequal" lua-rawequal)
(lua-rawset lua-globals "rawlen" lua-rawlen)
(lua-rawset lua-globals "next" lua-next-fn)
(lua-rawset lua-globals "pairs" lua-pairs)
(lua-rawset lua-globals "ipairs" lua-ipairs)
(lua-rawset lua-globals "unpack" lua-unpack)
(lua-rawset lua-globals "table" lua-table-lib)
(lua-rawset lua-globals "string" lua-string-lib)
(lua-rawset lua-globals "math" lua-math-lib)
(lua-rawset lua-globals "os" lua-os-lib)
