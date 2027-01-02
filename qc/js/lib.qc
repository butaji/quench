;; JAVASCRIPT'S LIBRARY. A method gets `this` in front of its arguments, listed or not. What a text, a number or a truth value has stands in one table.
(use "js/regexp.qc")
(use "js/node.qc")
;; What is shared with Lua gets only what the program wrote: no `this`, and numbers where it needs them.
(rare (js-made-number (x val)) val (js-number x))
(def (js-math k (f val) (self val) (x val) (y val)) val
  (let (x (if (or (int? x) (float? x)) x (js-made-number x)))
    (case k 0 (lib-sqrt f x) 1 (lib-abs f x) 2 (lib-floor f x) 3 (lib-ceil f x) (js-curve k f x y))))
(rare (js-curve k (f val) (x val) (y val)) val
  (case k 4 (lib-sin f x) 5 (lib-cos f x) 6 (lib-tan f x) 7 (lib-asin f x) 8 (lib-acos f x)
    9 (lib-atan f x (val 0)) 10 (lib-atan f x (js-made-number y)) 11 (lib-exp f x) 12 (lib-log f x (val 0)) (lib-random f (val 0) (val 0) (val 0))))
(family JS-MATH js-math 14)
;; the number that goes before all others; not a number before every one
(closed (js-first-of (l val) up) val
  (rec go (i 1 m (num-val (if up (fneg (num F-INF)) (num F-INF))))
    (if (>= i (list-count l)) m
      (let (v (js-number (list-at l i))) (go (+ i 1) (if (if up (lua-lt m v) (lua-lt v m)) v (and (float? v) (not (f= (num-of v) (num-of v)))) v m))))))
(closed (js-max (f val) (l val)) val (js-first-of l 1))
(closed (js-min (f val) (l val)) val (js-first-of l 0))
(closed (js-log (f val) (l val)) val (print-to 1 (lua-rest l 1)))
(apart (js-warn (f val) (l val)) val (print-to 2 (lua-rest l 1)))

;; What gives arrays holds the root of their methods.
(def (js-new (f val)) val (js-instance (loadv f 24) (val 0)))
(def (js-length) val (loadv ROOTS R-LEN))
(closed (js-length-set (a val) (v val) p) val
  (let (k (js-length))
    (do (field-set a k v (if (and p (key-at? (layout-of a) k p)) (slot-at a p) (field-slot a k))) v)))
(ahead (js-size (a val)) (max 0 (js-integer (lua-index a (js-length)))))
(def (js-at (a val) i) val (lua-index a (int-word i)))
(def (js-put (a val) i (v val)) (raw-set a (int-word i) v))
(def (js-sized (a val) n) val (do (js-length-set a (int-word n) 0) a))
;; Argument i as a place in 0..n: one below nought counts from the end, one that isn't there is `none`.
(ahead (js-pos (x val) n none) (if (= x 0) none (let (k (js-integer x)) (if (< k 0) (max 0 (+ n k)) (min k n)))))
(rare (js-place-in (l val) i n none) (js-pos (lua-pick l i) n none))

(closed (js-object (f val) (self val) (x val)) val
  (if (and (table? self) (let (m (meta-of self)) (not (or (= m 0) (= m (loadv ROOTS R-OBJECT-PROTO)))))) self   ; of a class that extends Object
    (or (table? x) (function-object? x) (= (raw-kind x) K-MADE)) x (js-nullish? x) (js-instance (loadv ROOTS R-OBJECT-PROTO) (val 0))
    (js-boxed x (js-instance (js-plain-proto x) (val 0)))))
(def (js-boolean (f val) (self val) (x val)) val (lua-bool (lua-truth x)))
(def (js-piece (f val) (x val)) val (js-as-text x))
(def (js-string (f val) (self val) (x val)) val (js-text x (and (str? x) 1)))
;; Compare the fractional part directly so adding 0.5 cannot round up early.
(def (js-round (f val) (self val) (x val)) val
  (if (int? x) x
    (let (n (as-float x) b (floor n))
      (num-val (if (f<= 0.5 (f- n b)) (if (f= b -1.0) (fneg 0.0) (f+ b 1.0)) b)))))
(def (js-power (f val) (a val) (b val)) val (lua-pow a b))
(def (js-pow (f val) (self val) (a val) (b val)) val (lua-pow (js-number a) (js-number b)))

;; TEXTS
(def (js-some (s val) from n) val (known-as K-STR (text-cut s from (max 0 n))))
(apart (js-char-at (f val) (self val) (x val)) val (let (s (js-as-text self) i (js-integer x)) (js-some s i (u< i (units s)))))
(def (js-code-at (f val) (self val) (x val)) val (let (s (js-as-text self) i (js-integer x)) (if (u< i (units s)) (int-val (unit-in s i)) (num-val (num F-NAN)))))
(apart (js-from-codes (f val) (l val)) val
  (rec go (i 1 s (text-buffer)) (if (= i (list-count l)) (text-done s) (go (+ i 1) (append-all s (unit-text (& (js-integer (list-at l i)) 0xffff)))))))
(apart (js-substring (f val) (self val) (x val) (y val)) val
  (let (s (js-as-text self) n (units s) a (max 0 (min n (js-integer x))) b (if y (max 0 (min n (js-integer y))) n))
    (js-some s (min a b) (- (max a b) (min a b)))))
(apart (js-substr (f val) (self val) (x val) (y val)) val
  (let (s (js-as-text self) n (units s) a (js-pos x n 0) k (if y (js-integer y) n)) (js-some s a (min k (- n a)))))
(def (js-slice-text (f val) (self val) (x val) (y val)) val (let (s (js-as-text self) n (units s) a (js-pos x n 0)) (js-some s a (- (js-pos y n n) a))))
(apart (js-concat-text (f val) (l val)) val
  (rec go (i 0 s (text-buffer)) (if (= i (list-count l)) (text-done s) (go (+ i 1) (append-all s (js-text (list-at l i) 0))))))
(closed (js-find-text (f val) (self val) (p val) (at val)) val
  (if (and (str? self) (str? p) (= at 0))
    (let (s (flat self) needle (flat p))
      (if (and (not (wide? s)) (not (wide? needle)))
        (let (sn (str-len s) pn (str-len needle))
          (if (= pn 0) (int-word 0) (< sn pn) (int-word -1) (int-word (text-in s needle 0))))
        (int-word (text-in s needle 0))))
    (let (s (flat (js-text self 0)) needle (flat (js-text p 0)))
      (int-word (text-in s needle (js-pos at (units s) 0))))))
(closed (js-search-this (self val) (name val)) val
  (if (js-nullish? self)
    (thrown (js-error-object (loadv ROOTS R-TYPE-ERROR-PROTO)
      (str-join (str-join (str-text "String.prototype.") name) (str-text " called on null or undefined"))))
    (js-text self 0)))
(closed (js-search-needle (needle val) (name val)) val
  (if (js-is-re needle)
    (thrown (js-error-object (loadv ROOTS R-TYPE-ERROR-PROTO)
      (str-join (str-join (str-text "first argument to String.prototype.") name) (str-text " must not be a regular expression"))))
    (js-text needle 0)))
(def (js-string-pos (at val) n)
  (let (x (js-float at)) (if (f< 0.0 x) (if (f< x (float n)) (trunc x) n) 0)))
;; An end position counts up to the match, a start position counts to it.
(closed (js-search-text (self val) (needle val) (at val) (name val) mode) val
  (let (s (js-search-this self name) p (js-search-needle needle name)
        n (units s) m (units p)
        pos (if (and (< mode 0) (= at 0)) n (js-string-pos at n))
        start (if (< mode 0) (- pos m) pos))
    (lua-bool (and (>= start 0) (<= (+ start m) n)
      (let (hit (text-in s p start)) (if mode (= hit start) (>= hit 0)))))))
(apart (js-includes (f val) (self val) (p val) (at val)) val (js-search-text self p at (str-text "includes") 0))
(apart (js-starts-with (f val) (self val) (p val) (at val)) val (js-search-text self p at (str-text "startsWith") 1))
(apart (js-ends-with (f val) (self val) (p val) (at val)) val (js-search-text self p at (str-text "endsWith") -1))
(apart (js-find-last (f val) (self val) (x val) (at val)) val
  (let (s (js-search-this self (str-text "lastIndexOf")) p (js-text x 0) n (units s) m (units p) from (js-number at)
        from (if (and (float? from) (not (f= (num-of from) (num-of from)))) n (js-string-pos from n)))
    (int-word (rec go (i (min from (- n m))) (if (or (< i 0) (rec same (k 0) (or (= k m) (and (= (unit-at s (+ i k)) (unit-at p k)) (same (+ k 1)))))) (max i -1) (go (- i 1)))))))
(apart (js-upper (f val) (self val)) val (js-cased (js-text self 0) 'a'))
(apart (js-lower (f val) (self val)) val (js-cased (js-text self 0) 'A'))
(closed (js-split (f val) (l val)) val
  (let (s (need-text 1 "split" (lua-first l)) n (units s) x (lua-pick l 1)
        limit (if (< (list-count l) 3) 0xffffffff (& (js-integer (lua-pick l 2)) 0xffffffff))
        a (js-instance (loadv f 24) (val 0)))
    (if (js-is-re x) (js-split-re a s x limit)
      (let (sep (if x (flat (js-text x 0)) (val 0)) m (if sep (units sep) -1))
        (let (count (if (and (= m 1) (not (wide? s)) (not (wide? sep)))
                (let (sf (flat s) b (str-byte sep 0) sp (+ (int sf) BYTES) sn (str-len sf))
                  (rec go1 (start 0 i 0)
                    (if (or (>= i limit) (> start sn)) i
                      (let (end (byte-at-or-end sp start sn b))
                        (raw-set a (int-word i) (units-part sf start (- end start)))
                        (if (= end sn) (+ i 1) (go1 (+ end 1) (+ i 1)))))))
                (rec go (start 0 i 0)
                  (if (or (>= i limit) (> start n) (and (= m 0) (= start n))) i
                    (let (end (if (< m 0) -1 (= m 0) (+ start 1) (text-in s sep start)))
                      (raw-set a (int-word i) (units-part s start (- (if (< end 0) n end) start)))
                      (if (< end 0) (+ i 1) (go (+ end m) (+ i 1))))))))
          (js-length-set a (int-word count) 0) a)))))

;; NUMBERS
(def (js-digit c) (if (u< (- c '0') 10) (- c '0') (u< (- (| c 32) 'a') 26) (+ (- (| c 32) 'a') 10) 99))
(apart (js-parse-int (f val) (self val) (x val) (by val)) val
  (let (s (js-text x 0) n (units s) from (rec go (i 0) (if (and (< i n) (js-white (unit-at s i))) (go (+ i 1)) i))
        c (if (< from n) (unit-at s from) 0) from (+ from (or (= c '-') (= c '+'))) base (js-integer by)
        hex (and (or (= base 0) (= base 16)) (< (+ from 1) n) (= (unit-at s from) '0') (= (| (unit-at s (+ from 1)) 32) 'x'))
        base (if hex 16 (= base 0) 10 base) from (+ from (* 2 hex))
        to (rec go (i from) (if (and (< i n) (< (js-digit (unit-at s i)) base)) (go (+ i 1)) i)))
    (if (= to from) (num-val (num F-NAN))
      (> (- to from) 10) (let (v (big-float-of (big-read (units-part s from (- to from)) 0 (- to from) base))) (if (= c '-') (lua-unm v) v))
      (let (v (rec go (i from v 0.0) (if (= i to) v (go (+ i 1) (f+ (f* v (float base)) (float (js-digit (unit-at s i)))))))) (short-form (if (= c '-') (fneg v) v))))))
(apart (js-parse-float (f val) (self val) (x val)) val
  (let (s (js-text x 0) n (units s) from (rec go (i 0) (if (and (< i n) (js-white (unit-at s i))) (go (+ i 1)) i)))
    (rec go (to (rec far (i from) (if (and (< i n) (let (c (| (unit-at s i) 32)) (or (u< (- (unit-at s i) '+') 15) (= c 'e')))) (far (+ i 1)) i)))
      (if (<= to from) (num-val (num F-NAN)) (let (v (as-number (units-part s from (- to from)))) (if v v (go (- to 1))))))))
(apart (js-is-nan (f val) (self val) (x val)) val (let (n (as-float x)) (lua-bool (not (f= n n)))))
(apart (js-is-finite (f val) (self val) (x val)) val (lua-bool (not (odd-num (as-float x)))))
(apart (js-number-of (f val) (self val) (x val)) val (let (x (js-plain x)) (if (big? x) (big-float-of x) (js-number-plain x))))
;; Number prototype methods accept Number primitives and their boxed values only.
(closed (js-number-this (self val)) val
  (let (x (js-unboxed self))
    (if (number? x) x
      (thrown (js-error-object (loadv ROOTS R-TYPE-ERROR-PROTO) (str-text "Number method called on incompatible receiver"))))))
(apart (js-number-to-string (f val) (self val) (radix val)) val
  (let (x (js-number-this self)
        r (if (= radix 0) 10
          (let (n (js-number radix) a (as-float n))
            (if (odd-num a) 0
              (int? n) (int-of n)
              (or (f< a 2.0) (not (f< a 37.0))) 0
              (trunc a)))))
    (if (or (< r 2) (> r 36))
      (thrown (js-error-object (loadv ROOTS R-RANGE-PROTO) (str-text "toString() radix must be between 2 and 36")))
      (js-in-base x (int-word r)))))
(apart (js-number-value-of (f val) (self val)) val (js-number-this self))
(apart (js-in-base (self val) (by val)) val
  (let (base (js-integer by) x (as-float self) neg (f< x 0.0) end (+ (fresh 1200) 1200))
    (if (or (str? self) (= by 0) (= base 10) (odd-num x)) (js-text self 0)
      (let (whole (if neg (fneg x) x)
            p (rec go (n (trunc whole) p end) (let (d (mod-of n base) p (do (store1 p -1 (if (< d 10) (+ '0' d) (+ 'a' (- d 10)))) (- p 1))) (if (= n d) p (go (/ (- n d) base) p))))
            p (if neg (do (store1 p -1 '-') (- p 1)) p) s (str-of p (- end p)))
        (rec go (rest (f- whole (float (trunc whole))) s s k 0)
          (if (or (= k 52) (f= rest 0.0)) s
            (let (x (f* rest (float base)) d (trunc x)) (go (f- x (float d)) (str-join (if (= k 0) (str-join s (letter '.')) s) (letter (if (< d 10) (+ '0' d) (+ 'a' (- d 10))))) (+ k 1)))))))))
(apart (js-show-plain (f val) (self val) (by val)) val (let (x (js-unboxed self)) (if (str? x) (js-text x 1) (big? x) (big-text x (if (= by 0) 10 (js-integer by))) (js-in-base x by))))
(apart (js-own-value (f val) (self val)) val (js-unboxed self))
(apart (js-itself (f val) (self val)) val self)
(apart (js-self-items (f val) (self val)) val (lua-first (lua-call-1 (loadv ROOTS R-ARRAY-ITEMS) (js-letters-of (js-text self 0)))))

;; OBJECTS
(apart (js-has-own (f val) (self val) (k val)) val
  (let (o (if (table? self) self (function-object? self) (js-home self) (val 0))) (lua-bool (if (str? self) (let (k (js-key k)) (or (= k (js-length)) (and (int? k) (u< (int-of k) (units self))))) (= o 0) 0 (js-proxy? o) (!= (proxy-asked o "told" (js-key-text k (js-key k))) 0) (js-has? o (if (number? k) k (named (js-text k 0))))))))
;; `[object What]`: what its tag says, or what it is. An object of a class of the library is told by the class, and one that is alone by itself.
(def (library-kinds) "Map Set WeakMap WeakSet WeakRef Date ArrayBuffer DataView Int8Array Uint8Array Uint8ClampedArray Int16Array Uint16Array Int32Array Uint32Array Float32Array Float64Array BigInt64Array BigUint64Array Math JSON ")
(rare (js-library-kind (x val)) val
  (let (all (+ (library-kinds) 8) g (loadv ROOTS R-GLOBALS))
    (rec go (p all)
      (let (n (rec past (n 0) (case (load1 (+ p n) 0) (' ' 0) n (past (+ n 1)))))
        (if (= n 0) (val 0)
          (let (name (named (str-of p n)) o (raw-get g name))
            (if (or (= o x) (and (function-object? o) (js-comes-from x (field-get (js-home o) (js-prototype))))) name (go (+ p n 1)))))))))
(def (js-kind-key) val (name-of "\s#kind"))
(def (is-of-kind root name) (raw-set (loadv ROOTS root) (js-kind-key) (name-of name)))
(def (js-tag-key) val (name-of "\stoStringTag"))
(def (somebody-answers?) (load8 ANSWERED-ANY 0))
(def (tag-answered?) (or (= (load8 ANSWERED-ANY 0) 2) (bit-of-room ANSWERED-NAMES (name-bit (js-tag-key)))))
(rare (js-kind-name (x val)) val
  (if (= x 0) (str-text "Undefined") (= x JS-NULL) (str-text "Null")
    (let (tag (js-told x (lua-index x (js-tag-key))))
      (if (str? tag) tag
        (and (str? x) (js-symbol-text? x)) (str-text "Symbol") (function-object? x) (if (js-kind x) (raw-get (js-above-function x) (js-tag-key)) (str-text "Function")) (js-array-like? x) (str-text "Array")
        (let (known (js-read x (js-kind-key)) m (if (str? known) known (meta-of x)))
          (if (str? known) known (or (= m 0) (= m (loadv ROOTS R-OBJECT-PROTO))) (if (= x (loadv ROOTS R-GLOBALS)) (str-text "global") (js-library-kind x)) (js-library-kind x)))))))
(apart (js-show-object (f val) (self val)) val (let (k (js-kind-name self)) (str-join (str-join (str-text "[object ") (if k k (str-text "Object"))) (letter ']'))))
(closed (js-delete (f val) (t val) (k val)) val
  (let (key (key-of (if (number? k) k (named (js-text k 0)))) world (= t (loadv ROOTS R-GLOBALS)) bindings (loadv ROOTS R-BINDINGS))
    (if (and world (= (raw-get bindings key) FALSE)) (val FALSE)
      (let (o (js-own-holder t)) (and (!= o 0) (js-proxy? o))) (lua-bool (js-truth-of (proxy-asked (js-own-holder t) "deleteProperty" (js-key-text key key))))
      (do (if world (raw-set bindings key (val 0))) (if (and (int? key) (js-any-array? t)) (note-in-list t HOLES))
          (key-goes (if (function-object? t) (js-home t) (need-table 1 "delete" t)) key) (val TRUE)))))

;; ARRAYS. Only a list that grows can make an array longer, so no other write asks for its length. Who sets `length` first takes away what lies behind it.
;; Keep the length lookup and conversion shared on the list growth path.
(rare (js-longer (t val) i)
  (if (js-any-array? t)
    (let (slot (field-slot t (js-length)))
      (if (and slot (u< i 4294967295) (>= i (js-integer (loadv slot 0))))
        (let (gap (> i (js-integer (loadv slot 0)))) (do (field-set t (js-length) (int-word (+ i 1)) slot) (if gap (note-in-list t HOLES)) 0)) 0)) 0))
(closed (js-cut (f val) (t val) (v val)) val
  (do (if (js-any-array? t)
        (let (to (js-integer v)) (if (> to (js-size t)) (note-in-list t HOLES)) (rec go (i (- (js-size t) 1)) (if (>= i to) (do (js-put t i (val 0)) (go (- i 1)))))))
      (val 0)))
(closed (js-new-array (f val) (l val)) val
  (let (this (lua-first l) a (if (table? this) this (js-instance (field-get (js-home f) (js-prototype)) (val 0)))
        n (- (list-count l) 1) x (lua-pick l 1) size (and (= n 1) (number? x)))
    (if (not size) (rec go (i 0) (if (< i n) (do (raw-set a (int-word i) (list-at l (+ i 1))) (go (+ i 1))))))
    (let (len (if size (whole-of x) (int-word n)))
      (if (or (not len) (not (u< (int-of len) 4294967296))) (thrown (range-error "Invalid array length")))
      ;; room for all at once: who names a size fills it. A list that lies in its table with enough of it stays there: code may rely on its place
      (if (and size (u< (- (int-of len) FIRST-ROOM) MOST-SIZED) (not (roomy? (list-of a) (int-of len)))) (list-set a (block-grown K-ARRAY a (list-of a) (+ 1 (int-of len)))))
      (if (and size (> (int-of len) 0)) (note-in-list a HOLES))
      (if (not (js-array? a)) (note-in-list a OF-ARRAY))
      (js-length-set a len 0) a)))
(def MOST-SIZED (<< 1 20))
;; The length, OLD until now at place P of layout WAS (0: nowhere known), is NEXT: a plain write where nobody counts on what stood there.
(def (length-becomes (a val) (k val) (was val) p (old val) (next val)) val
  (if (and p (small? old) (small? next) (let (l (layout-of a)) (and (= l was) (= (load8 l 80) 0) (= (load8 l 88) 0))))
    (do (store8 (slot-at a p) 0 next) next)
    (js-length-set a next p)))
;; PUSH OF ONE VALUE, its length at `known`. A call opens it where the facts name that place, all others share js-push-any.
(def (push-at (a val) (v val) known) val
  (let (k (js-length))
    (if known
      (if (= (facts-say F-DENSE (val 0) a) 1)
        (let (list (list-of a) n (load4 list 8) next (int-word (+ n 1)))
          (do (at-end a list n v) (put-slot a known next) next))
        (let (n (max (js-integer (field-at a k known)) 0) next (int-word (+ n 1)))
          (do (raw-set a (int-word n) v) (put-slot a known next) next)))
      (let (l0 (layout-of a) p (checked-place l0 k)
            old (slot-get (slot-or-hash a k p))
            n (max 0 (js-integer old))
            next (int-word (+ n 1)))
        (do (raw-set a (int-word n) v) (length-becomes a k l0 p old next))))))
;; THE USUAL ARRAY: of no class of its own, its length the first name of a layout that nobody watches, as large as its list, which belongs to it alone and
;; has nothing beside it. Then the end of the list is the end of the array: one look at each of these, no name is looked for. N is the count of its list.
(def (usual-array? (a val) (l val) (list val) n)
  (and (not (compact? a)) (= (loadv a 24) (loadv ROOTS R-ARRAY-PROTO)) (= (at (keys-of l) 0) (js-length)) (= (nth-slot a 0) (int-word n))
       (u< (load4 list 12) OF-ARRAY) (= (| (load8 l 80) (load8 l 88)) 0)))
(def (length-now (a val) n) val (let (v (int-word n)) (do (nth-slot-set a 0 v) v)))
(closed (js-push-on (f val) (a val) (v val)) val
  (if (and (table? a) (!= v 0) (let (list (list-of a) n (load4 list 8)) (and (roomy? list (+ n 1)) (usual-array? a (layout-of a) list n))))
    (let (list (list-of a) n (load4 list 8)) (do (list-end-in list n v) (length-now a (+ n 1))))
    (js-push-other f a v)))
(rare (js-push-other (f val) (a val) (v val)) val (if (js-proxied? a) (let (b (proxy-begun (list-1 a))) (proxy-done a b (js-push-other f (lua-first b) v))) (push-at (need-table 1 "push" a) v 0)))
(closed (js-push-any (a val) (v val)) val (push-at (need-table 1 "push" a) v 0))
(closed (js-push (f val) (l val)) val
  (if (js-proxied? (lua-first l)) (let (b (proxy-begun l)) (proxy-done (lua-first l) b (js-push f b))) (= (list-count l) 2) (js-push-any (list-at l 0) (list-at l 1))
    (let (a (need-table 1 "push" (lua-first l)) k (js-length) p (checked-place (layout-of a) k)
          n (max 0 (js-integer (slot-get (slot-or-hash a k p)))))
      (rec go (i 1)
        (if (< i (list-count l))
          (do (raw-set a (int-word (+ n (- i 1))) (list-at l i)) (go (+ i 1)))
          (js-length-set a (int-word (+ n (- i 1))) p))))))
;; The last one goes, the length at KNOWN as for `push-at`.
(def (pop-at (a val) known) val
  (let (k (js-length) was (if known (val 0) (layout-of a)) p (if known known (checked-place was k)) old (if known (field-at a k known) (slot-get (slot-or-hash a k p))) n (max 0 (js-integer old)))
    (if (= n 0) (val 0)
      (let (last (int-word (- n 1)) list (list-of a) many (load4 list 8) x (if (u< (- n 1) many) (at list n) (val 0)) v (if x x (lua-index a last)))
        (if (and x (= n many) (not (and (facts-say F-SHARED (val 0) a) (shared? list)))) (list-drops list n) (raw-set a last (val 0))) (if known (put-slot a known last) (length-becomes a k was p old last)) v))))
(closed (js-pop (f val) (self val)) val
  (if (and (table? self) (let (list (list-of self) n (load4 list 8)) (and (> n 0) (usual-array? self (layout-of self) list n))))
    (let (list (list-of self) n (load4 list 8) v (at list n)) (do (list-drops list n) (length-now self (- n 1)) v))
    (js-pop-other f self)))
(rare (js-pop-other (f val) (self val)) val (if (js-proxied? self) (let (b (proxy-begun (list-1 self))) (proxy-done self b (js-pop f (lua-first b)))) (pop-at (need-table 1 "pop" self) 0)))
(apart (js-shift (f val) (self val)) val
  (if (js-proxied? self) (let (b (proxy-begun (list-1 self))) (proxy-done self b (js-shift f (lua-first b)))) (let (a (need-table 1 "shift" self) n (js-size a) first (js-at a 0))
    (if (= n 0) (val 0)
      (do (rec go (i 1) (if (< i n) (do (js-put a (- i 1) (js-at a i)) (go (+ i 1))))) (js-put a (- n 1) (val 0)) (js-sized a (- n 1)) first)))))
(apart (js-unshift (f val) (l val)) val
  (if (js-proxied? (lua-first l)) (let (b (proxy-begun l)) (proxy-done (lua-first l) b (js-unshift f b))) (let (a (need-table 1 "unshift" (lua-first l)) n (js-size a) k (- (list-count l) 1))
    (rec go (i (- n 1)) (if (>= i 0) (do (js-put a (+ i k) (js-at a i)) (go (- i 1)))))
    (rec go (i 0) (if (< i k) (do (js-put a i (list-at l (+ i 1))) (go (+ i 1)))))
    (js-sized a (+ n k)) (int-word (+ n k)))))
(apart (js-copied (to val) at (a val) from n) val
  (rec go (i 0) (if (< i n) (do (js-put to (+ at i) (js-at a (+ from i))) (go (+ i 1))) (do (if (and (js-any-array? a) (list-says? a HOLES)) (note-in-list to HOLES)) (js-sized to (+ at (max n 0)))))))
;; R, which a method of array o has made, as one of o's class.
(def (js-like (f val) (self val) (o val) (r val)) val (if (js-kin? o) (js-of-kin o r) r))
(rare (js-of-kin (o val) (r val)) val
  (let (c (js-read o (name-of "constructor")) s (if (js-nullish? c) (val 0) (js-read c (name-of "\sspecies"))) c (if (= s 0) c s)) (js-made-in o o c r)))
(def (js-made-in (f val) (self val) (c val) (r val)) val (if (and (function-object? c) (!= c (global "Array")) (not (js-nonconstructor? c))) (js-in-class c r) r))
(rare (js-in-class (c val) (r val)) val
  (let (t (js-instance (lua-index c (js-prototype)) (val 0)) t (js-result (lua-first (lua-call-1 (js-constructor c t) t)) t))
    (js-copied t 0 r 0 (js-size r))))
(apart (js-slice (f val) (l val)) val (if (js-proxied? (lua-first l)) (let (b (proxy-begun l)) (proxy-done (lua-first l) b (js-slice f b))) (let (a (lua-first l) n (js-size a) from (js-place-in l 1 n 0)) (js-like f a a (js-copied (js-new f) 0 a from (- (js-place-in l 2 n n) from))))))
(apart (js-concat (f val) (l val)) val
  (let (to (js-new f))
    (rec go (i 0 n 0)
      (if (= i (list-count l)) (js-like f to (lua-first l) to)
        (let (x (list-at l i) x (if (and (js-proxied? x) (js-array-like? x)) (proxy-plain x) x))
          (if (js-any-array? x) (do (js-copied to n x 0 (js-size x)) (go (+ i 1) (+ n (js-size x))))
            (do (js-put to n x) (js-sized to (+ n 1)) (go (+ i 1) (+ n 1)))))))))
(apart (js-splice (f val) (l val)) val
  (if (js-proxied? (lua-first l)) (let (b (proxy-begun l)) (proxy-done (lua-first l) b (js-splice f b))) (let (a (need-table 1 "splice" (lua-first l)) n (js-size a) from (js-place-in l 1 n 0) k (if (< (list-count l) 3) (- n from) (max 0 (min (js-integer (lua-pick l 2)) (- n from))))
        out (js-copied (js-new f) 0 a from k) new (max 0 (- (list-count l) 3)) rest (js-copied (js-new f) 0 a (+ from k) (- n from k)))
    (rec go (i 0) (if (< i new) (do (js-put a (+ from i) (list-at l (+ i 3))) (go (+ i 1)))))
    (js-copied a (+ from new) rest 0 (- n from k))
    (rec go (i (- (+ n new) k)) (if (< i n) (do (js-put a i (val 0)) (go (+ i 1)))))
    (js-like f a a out))))
(apart (js-reverse (f val) (self val)) val
  (if (js-proxied? self) (let (b (proxy-begun (list-1 self))) (proxy-done self b (js-reverse f (lua-first b)))) (let (a (need-table 1 "reverse" self) n (js-size a))
    (rec go (i 0) (if (< i (- n i 1)) (let (x (js-at a i)) (do (js-put a i (js-at a (- n i 1))) (js-put a (- n i 1) x) (go (+ i 1)))))) a)))
(apart (js-joined (a val) (by val)) val
  (let (a (if (js-proxied? a) (proxy-plain a) a) n (js-size a))
    (rec go (i 0 s (text-buffer))
      (if (= i n) (text-done s)
        (let (x (js-at a i) s (if i (append-all s by) s)) (go (+ i 1) (if (js-nullish? x) s (append-all s (js-text x 0)))))))))
(apart (js-join (f val) (self val) (by val)) val (js-joined self (if (= by 0) (letter ',') (js-text by 0))))
(apart (js-show-array (f val) (self val)) val (js-joined self (letter ',')))
(closed (js-find (f val) (l val)) val
  (let (a (lua-first l) a (if (js-proxied? a) (proxy-plain a) a) n (js-size a) x (lua-pick l 1)) (int-word (rec go (i (js-place-in l 2 n 0)) (if (>= i n) -1 (lua-eq (js-at a i) x) i (go (+ i 1)))))))
;; Two sorted halves become one, and what is equal keeps its order.
(def (js-behind? (a val) (b val) (by val))
  (if (= a 0) (!= b 0) (= b 0) 0 (= by 0) (str-less (js-text b 0) (js-text a 0))
    (let (r (lua-first (lua-call-3 by (val 0) a b)))
      (if (int? r) (> (int-of r) 0) (f< 0.0 (as-float r))))))
(apart (js-sort-part (a val) (b val) (by val) from n)
  (if (> n 1)
    (let (k (/ n 2) end (+ from n) half (+ from k))
      (js-sort-part a b by from k) (js-sort-part a b by half (- n k))
      (rec go (i from) (if (< i half) (do (list-put b i (list-at a i)) (go (+ i 1)))))
      (rec go (i from j half to from)
        (if (= i half) 0
          (and (< j end) (js-behind? (list-at b i) (list-at a j) by)) (do (list-put a to (list-at a j)) (go i (+ j 1) (+ to 1)))
          (do (list-put a to (list-at b i)) (go (+ i 1) j (+ to 1))))))))
(apart (js-sort (f val) (self val) (by val)) val
  (if (js-proxied? self) (let (b (proxy-begun (list-1 self))) (proxy-done self b (js-sort f (lua-first b) by))) (let (a (need-table 1 "sort" self) n (js-size a) l (fixed-list n) spare (fixed-list n))
    (rec go (i 0) (if (< i n) (do (list-put l i (js-at a i)) (go (+ i 1)))))
    (js-sort-part l spare by 0 n)
    (rec go (i 0) (if (< i n) (do (js-put a i (list-at l i)) (go (+ i 1))))) a)))

(closed (js-error (f val) (self val) (message val)) val
  (if (and (table? self) (js-comes-from self (loadv ROOTS R-ERROR-PROTO))) (do (if message (raw-set self (name-of "message") (js-text message 0))) self)
    (js-error-object (field-get (js-home f) (js-prototype)) message)))
(def (js-error-object (proto val) (message val)) val
  (let (e (js-instance proto (val 0)))
    (if message (raw-set e (name-of "message") (js-text message 0))) e))
(def (range-error text) val (js-error-object (loadv ROOTS R-RANGE-PROTO) (str-text text)))
(apart (js-show-error (f val) (self val)) val
  (let (n (js-read self (name-of "name")) m (js-read self (name-of "message")) n (js-text n 0) m (if (= m 0) (empty-str) (js-text m 0)))
    (if (= (str-len m) 0) n (= (str-len n) 0) m (str-join n (str-join (str-text ": ") m)))))
;; What a program says that ends with M thrown: as Node does it, without asking M how it wants to be shown.
(closed (js-last-words (m val)) val
  (if (not (js-object? m)) (js-text m 1) (= (js-read m (name-of "name")) 0) (js-show-object m m) (js-show-error m m)))
(apart (js-show-regexp (f val) (self val)) val (str-join (str-text "/") (str-join (js-re-source self) (str-join (str-text "/") (re-flags-text (js-re-flags self))))))
(closed (js-resolve (f val) (g val) (key val)) val
  (if (or (field-get g key) (field-get (loadv ROOTS R-BINDINGS) key)) (val 0)
    (thrown (js-error-object (loadv ROOTS R-REFERENCE-PROTO) (str-join key (str-text " is not defined"))))))
;; While the program runs, a name that is nowhere may still be one of the library's, whose text nobody has read yet (js/own.qc).
(closed (js-resolve-later (f val) (g val) (key val)) val
  (if (field-slot g key) (val 0) (do (if (field-get (loadv ROOTS R-BINDINGS) key) 0 (js-library-later key)) (js-resolve f g key))))   ; one that was given `undefined` is there; a finished program can't tell it from one that is only asked for
;; Binding attributes survive even when the value is undefined. Dynamic
;; assignments can create deletable globals, script declarations cannot.
(closed (js-create-global (f val) (g val) (key val)) val
  (let (bindings (loadv ROOTS R-BINDINGS))
    (if (not (field-get bindings key)) (raw-set bindings key (val TRUE))) (val 0)))
(def (js-error-prototype name (base val)) val
  (let (f (global name) p (js-instance base (val 0)) n (name-of name))
    (js-makes name p)
    (raw-set (js-home f) (name-of "name") n)
    (raw-set p (name-of "constructor") f)
    (raw-set p (name-of "name") n) p))
(use "js/eval.qc")
(use "js/modules.qc")
(use "js/later.qc")
;; What a function of the library says is its `length`, plus one as for any function, stands above the three bits of the library: 1 where nothing is said.
(def TAKES-NONE (<< 1 3)) (def TAKES-TWO (<< 3 3)) (def ALL-TWO (+ ALL TAKES-TWO)) (def ALL-ROOT-TWO (+ ALL-ROOT TAKES-TWO))
(data (JS-GLOBALS)
  (R-GLOBALS ("eval" js-eval) ("SyntaxError" js-error) ("RangeError" js-error) ("TypeError" js-error) ("Error" js-error) ("ReferenceError" js-error) ("Object" js-object) ("Function" js-new-function ALL) ("Array" js-new-array ALL) ("RegExp" js-new-regexp ALL-ROOT-TWO R-REGEXP-PROTO) ("__RegExp" js-pattern) ("String" js-string) ("Number" js-number-of) ("Boolean" js-boolean)
    ("parseInt" js-parse-int TAKES-TWO) ("parseFloat" js-parse-float) ("isNaN" js-is-nan) ("isFinite" js-is-finite) ("BigInt" js-big-int))
  (R-OBJECT-PROTO ("hasOwnProperty" js-has-own) ("toString" js-show-object TAKES-NONE))
  (R-FUNCTION-PROTO ("call" js-call ALL) ("apply" js-apply ALL-TWO) ("toString" js-show-function TAKES-NONE))
  (R-REGEXP-PROTO ("exec" js-re-exec) ("test" js-re-test) ("toString" js-show-regexp TAKES-NONE))
  ("console" ("log" js-log ALL) ("info" js-log ALL) ("debug" js-log ALL) ("error" js-warn ALL) ("warn" js-warn ALL))
  ("Math" ("pow" js-pow TAKES-TWO) ("round" js-round) ("max" js-max ALL-TWO) ("min" js-min ALL-TWO)
    ("sqrt" "abs" "floor" "ceil" "sin" "cos" "tan" "asin" "acos" "atan" "atan2" "exp" "log" "random" JS-MATH)))
(data (JS-METHODS)
  (R-NUMBERS ("toString" js-number-to-string) ("valueOf" js-number-value-of TAKES-NONE))
  (R-BIGS ("toString" js-show-plain TAKES-NONE) ("valueOf" js-own-value TAKES-NONE))
  (R-BOOLS ("toString" js-show-plain TAKES-NONE) ("valueOf" js-own-value TAKES-NONE))
  (R-ERROR-PROTO ("toString" js-show-error TAKES-NONE))
  (R-STRINGS ("split" js-split ALL-ROOT-TWO R-ARRAY-PROTO)
    ("charAt" js-char-at) ("charCodeAt" js-code-at) ("substring" js-substring TAKES-TWO) ("substr" js-substr TAKES-TWO)
    ("slice" js-slice-text TAKES-TWO) ("concat" js-concat-text ALL) ("indexOf" js-find-text) ("lastIndexOf" js-find-last)
    ("includes" js-includes) ("startsWith" js-starts-with) ("endsWith" js-ends-with)
    ("toUpperCase" js-upper TAKES-NONE) ("toLowerCase" js-lower TAKES-NONE) ("\siterator" js-self-items TAKES-NONE) ("toString" js-show-plain TAKES-NONE) ("valueOf" js-own-value TAKES-NONE)
    ("match" js-str-match ALL-ROOT R-REGEXP-PROTO) ("search" js-str-search ALL-ROOT R-REGEXP-PROTO) ("replace" js-str-replace TAKES-TWO))
  (R-ARRAY-PROTO ("slice" js-slice ALL-ROOT-TWO R-ARRAY-PROTO) ("concat" js-concat ALL-ROOT R-ARRAY-PROTO) ("splice" js-splice ALL-ROOT-TWO R-ARRAY-PROTO)
    ("push" js-push ALL) ("pop" js-pop TAKES-NONE) ("shift" js-shift TAKES-NONE) ("unshift" js-unshift ALL) ("reverse" js-reverse TAKES-NONE)
    ("values" "keys" "entries" JS-ITEMS TAKES-NONE) ("join" js-join) ("toString" js-show-array TAKES-NONE) ("indexOf" js-find ALL) ("sort" js-sort)))
;; A maker's own properties, with what its objects get.
(def (js-makes name (p val)) (let (h (new-table)) (do (meta-set h (loadv ROOTS R-FUNCTION-PROTO)) (raw-set h (js-prototype) p) (raw-set h (name-of "name") (name-of name)) (store8 (global name) 16 h))))
(closed (js-sure-bits) val (let (s (string-room 1024 1)) (rec go (i 0) (if (< i 1024) (do (store8 (+ (int s) BYTES i) 0 0) (go (+ i 8))) s))))
(closed (js-library)
  (let (g (new-table) o (new-table) methods (new-table) re (new-table))
    (store8 ROOTS R-GLOBALS g) (store8 ROOTS R-LOADED (new-table)) (store8 ROOTS R-STRINGS (new-table)) (arg-made)
    (store8 ROOTS R-OBJECT-PROTO o) (meta-set (loadv ROOTS R-STRINGS) o) (store8 ROOTS R-FUNCTION-PROTO methods) (store8 ROOTS R-REGEXP-PROTO re)
    (meta-set methods o) (meta-set re o) (store8 ROOTS R-HIDDEN (name-of "\s#hidden")) (store8 ROOTS R-MAKER (name-of "constructor"))
    (raw-set methods (js-length) (int-word 0))
    (bind-all (JS-GLOBALS)) (bind-list g (JS-OWN))
    (store8 ROOTS R-ERROR-PROTO (js-error-prototype "Error" o))
    (store8 ROOTS R-REFERENCE-PROTO (js-error-prototype "ReferenceError" (loadv ROOTS R-ERROR-PROTO)))
    (store8 ROOTS R-SYNTAX-PROTO (js-error-prototype "SyntaxError" (loadv ROOTS R-ERROR-PROTO)))
    (store8 ROOTS R-RANGE-PROTO (js-error-prototype "RangeError" (loadv ROOTS R-ERROR-PROTO)))
    (store8 ROOTS R-TYPE-ERROR-PROTO (js-error-prototype "TypeError" (loadv ROOTS R-ERROR-PROTO)))
    (store8 ROOTS R-EVAL (global "eval"))
    (store8 ROOTS R-BINDINGS (new-table)) (store8 ROOTS R-SURE (js-sure-bits)) (store8 ROOTS R-CALLED (new-table)) (store8 ROOTS R-SPOKEN (new-table))
    (js-bind-global (name-of "undefined"))
    (raw-set g (name-of "this") g) (raw-set g (name-of "globalThis") g)
    (let (fp (closure-with js-empty-function methods) f (global "Function"))
      (store8 fp 8 (| (load8 fp 8) JS-NONCONSTRUCTOR))
      (store8 ROOTS R-FUNCTION-OBJECT fp) (js-makes "Function" fp)
      (raw-set methods (name-of "name") (empty-str))
      (raw-set methods (loadv ROOTS R-MAKER) f)
      (raw-set (js-home f) (name-of "name") (name-of "Function"))
      (raw-set (js-home f) (js-length) (int-word 1)))
    (store8 ROOTS R-NUMBERS (js-instance o (val 0))) (raw-set (loadv ROOTS R-NUMBERS) (js-value-key) (int-word 0)) (store8 ROOTS R-BOOLS (js-instance o (val 0))) (store8 ROOTS R-BIGS (js-instance o (val 0))) (js-makes "Number" (loadv ROOTS R-NUMBERS)) (js-makes "Boolean" (loadv ROOTS R-BOOLS)) (js-makes "BigInt" (loadv ROOTS R-BIGS))
    (js-makes "Object" o) (js-makes "RegExp" re) (js-makes "String" (loadv ROOTS R-STRINGS))
    (store8 ROOTS R-ARRAY-PROTO (field-get (js-home (global "Array")) (js-prototype)))
    (raw-set (js-home (global "Array")) (name-of "name") (name-of "Array"))
    (bind-all (JS-METHODS)) (later-library) (raw-set (loadv ROOTS R-ARRAY-PROTO) (js-iterator-key) (raw-get (loadv ROOTS R-ARRAY-PROTO) (name-of "values")))
    (store8 ROOTS R-GIVEN-PROTO (js-instance o (val 0))) (raw-set (loadv ROOTS R-GIVEN-PROTO) (js-iterator-key) (raw-get (loadv ROOTS R-ARRAY-PROTO) (name-of "values")))
    (is-of-kind R-ERROR-PROTO "Error") (is-of-kind R-REGEXP-PROTO "RegExp") (is-of-kind R-GIVEN-PROTO "Arguments")
    (is-of-kind R-NUMBERS "Number") (is-of-kind R-STRINGS "String") (is-of-kind R-BOOLS "Boolean") (is-of-kind R-BIGS "BigInt")
    (js-hides o) (js-hides (loadv ROOTS R-NUMBERS)) (js-hides (loadv ROOTS R-BOOLS)) (js-hides (loadv ROOTS R-BIGS)) (js-hides methods) (js-hides re) (js-hides (loadv ROOTS R-ARRAY-PROTO)) (js-hides (loadv ROOTS R-ERROR-PROTO))
    (store8 ROOTS R-ARRAY-ITEMS (raw-get (loadv ROOTS R-ARRAY-PROTO) (name-of "values")))
    (bind-lib (js-home (global "String")) "fromCharCode" js-from-codes ALL 0)
    (raw-set g (name-of "NaN") (num-val (num F-NAN))) (raw-set g (name-of "Infinity") (num-val (num F-INF)))
    (let (m (global "Math"))
      (raw-set m (name-of "PI") (num-val (num PI-BITS))) (raw-set m (name-of "E") (num-val (num 0x4005bf0a8b145769)))
      (raw-set m (name-of "LN2") (num-val (num 0x3fe62e42fefa39ef))) (raw-set m (name-of "LN10") (num-val (num 0x40026bb1bbb55516))) 0)))
(use "wasm/script.qc")     ; what `#wasm` and the like in js/own.qc are
