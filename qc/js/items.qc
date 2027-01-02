;; ONE ITEM AFTER THE OTHER, as `for (of)`, `...` and patterns take them. An array gives its items by their place, anything else has an iterator that is asked.
;; An array as all are, whose items are read without asking anybody, and one of a class that extends Array as well.
(def (js-array? (x val)) (and (table? x) (= (meta-of x) (loadv ROOTS R-ARRAY-PROTO))))
(def (js-kin? (x val)) (and (table? x) (not (compact? x)) (list-says? x OF-ARRAY)))
(def (js-any-array? (x val)) (or (js-array? x) (js-kin? x)))
(def (js-by-place? (x val)) (and (table? x) (or (= (meta-of x) (loadv ROOTS R-ARRAY-PROTO)) (typed? (list-of x)))))
(def (js-end-mark) val (val (- AT-HAND 3)))
(def (js-goes-on (v val)) (!= v (js-end-mark)))
(def (js-empty) val (js-sized (js-instance (loadv ROOTS R-ARRAY-PROTO) (val 0)) 0))
(def (js-items-of (f val) (x val)) val (if (js-array? x) x (js-iterator-of x)))
(closed (js-iterator-of (x val)) val
  (if (str? x) (if (wide? x) (js-letters-of x) x)
    (let (b (if (table? x) (raw-get x (name-of "\s#map")) (val 0)))
      (if (and (!= b 0) (= (raw-get x (js-iterator-key)) 0)
               (= (js-told x (lua-index x (js-iterator-key))) (raw-get (loadv ROOTS R-GLOBALS) (name-of "\s#mi"))))
        (stay-4 (js-map-iter-tag) (stay-at b 1) (stay-at b 2) (int-word 0))
        (let (f (if (= x 0) x (js-told x (lua-index x (js-iterator-key)))))
          (if (= f 0) (fails "value is not iterable")
            (and (= f (loadv ROOTS R-ARRAY-ITEMS)) (js-by-place? x)) x
            (= f (loadv ROOTS R-ARRAY-ITEMS)) (let (x (if (js-proxied? x) (proxy-plain x) x)) (rec go (a (js-empty) i 0) (if (< i (js-size x)) (do (js-push-any a (js-at x i)) (go a (+ i 1))) a)))
            (lua-first (lua-call-1 f x))))))))
(closed (js-letters-of (s val)) val
  (let (s (flat s) n (units s))
    (rec go (a (js-empty) i 0)
      (if (>= i n) a
        (let (many (+ 1 (two-units? (code-at s i)))) (do (js-push-any a (units-part s i many)) (go a (+ i many))))))))
(closed (js-stepped (it val)) val
  (let (r (lua-first (lua-call-1 (js-read it (name-of "next")) it)))
    (if (js-truth-of (js-read r (name-of "done"))) (js-end-mark) (js-read r (name-of "value")))))
(def (js-truth-of (v val)) (lua-truth v))
(def (js-map-iter-tag) val (val (- AT-HAND 4)))
(def (js-map-iter? (it val)) (and (= (raw-kind it) K-VALS) (= (stay-at it 0) (js-map-iter-tag))))
(closed (js-map-next (it val)) val
  (let (ks (stay-at it 1) vs (stay-at it 2) n (js-size ks)
        kl (list-of ks) vl (list-of vs)
        fast (and (u< n (load4 kl 8)) (u< n (load4 vl 8))))
    (rec go (i (int-of (stay-at it 3)))
      (if (>= i n) (js-end-mark)
        (let (k (if fast (at kl (+ i 1)) (js-at ks i)))
          (if (= k ks) (go (+ i 1))
            (let (v (if fast (at vl (+ i 1)) (js-at vs i))
                  pair (js-instance (loadv ROOTS R-ARRAY-PROTO) (val 0)))
              (js-put pair 0 k)
              (js-put pair 1 v)
              (js-sized pair 2)
              (stay-put it 3 (int-word (+ i 1)))
              pair)))))))
(def (js-next-item (f val) (it val) (n val)) val
  (if (js-filled? it)
    (let (i (int-of n)) (if (< i (js-size it)) (js-at it i) (js-end-mark)))
    (str? it)
    (let (s (flat it) i (int-of n)) (if (u< i (str-len s)) (letter (str-byte s i)) (js-end-mark)))
    (js-map-iter? it)
    (js-map-next it)
    (js-by-place? it) (if (lua-lt n (js-read it (js-length))) (lua-index it n) (js-end-mark))
    (js-stepped it)))
(def (js-nth-item (f val) (it val) (n val)) val
  (if (str? it) (let (s (flat it) i (int-of n)) (if (u< i (str-len s)) (letter (str-byte s i)) (val 0)))
    (js-by-place? it) (lua-index it n)
    (let (v (js-stepped it)) (if (js-goes-on v) v (val 0)))))
(closed (js-rest-items (f val) (it val) (n val)) val (rec go (a (js-empty) i (int-of n)) (let (v (js-next-item it it (int-word i))) (if (js-goes-on v) (do (js-push-any a v) (go a (+ i 1))) a))))
;; Who stops before the end says so. V: what was taken last.
(def (js-items-shut (f val) (it val) (v val)) val (if (or (str? it) (js-map-iter? it) (js-by-place? it) (not (js-goes-on v))) (val 0) (js-stopped it)))
(closed (js-stopped (it val)) val (let (f (js-read it (name-of "return"))) (if (= f 0) f (lua-first (lua-call-1 f it)))))
(closed (js-join-items (f val) (a val) (x val)) val (let (it (js-items-of f x)) (rec go (i 0) (let (v (js-next-item it it (int-word i))) (if (js-goes-on v) (do (js-push-any a v) (go (+ i 1))) a)))))
(def (js-add-item (f val) (a val) (v val)) val (do (js-push-any a v) a))
;; A list of values as an array, and back.
(closed (js-array-of (f val) (l val)) val
  (let (n (list-count l) a (js-empty)) (rec go (i 0) (if (< i n) (do (js-put a i (list-at l i)) (go (+ i 1))))) (js-sized a n)))
(closed (js-list-of (f val) (a val)) val
  (let (n (js-size a) l (fixed-list n)) (rec go (i 0) (if (< i n) (do (list-put l i (js-at a i)) (go (+ i 1))) l))))
(closed (js-pieces-over (f val) (a val)) val
  (let (said (js-empty) raw (js-empty))
    (rec go (i 0) (if (< i (js-size a)) (do (js-push-any said (js-at a i)) (js-push-any raw (js-at a (+ i 1))) (go (+ i 2)))))
    (raw-set said (name-of "raw") raw) said))

;; FIELDS, all at once. What stands in an object up to its mark is hidden: what the library and a class give is there, but no loop over the names finds it.
(def (js-hidden-key) val (loadv ROOTS R-HIDDEN))
(def (js-hides (t val)) (do (raw-set t (js-hidden-key) (val TRUE)) 0))
;; The mark says how many are hidden if that is more than stand in front of it.
(def (js-hides-so-far (t val)) (do (raw-set t (js-hidden-key) (int-word (keys-count (layout-of t)))) 0))
;; A name of the engine itself: no program can write it.
(def (js-own-name? (k val)) (and (str? k) (js-symbol-text? k)))
(def (js-hidden? (t val) p) (or (js-never-shown? t (place-key t p)) (js-covered? t p)))
(def (js-covered? (t val) p) (or (let (x (place-value t p)) (and (js-block? x) (not (& (int-of (stay-at x A-LETS)) LETS-SHOW)))) (and (perhaps-in? (layout-of t) (js-hidden-key)) (js-hidden-by-mark? t p))))
;; What goes along when all fields do: symbols of the program, too.
(def (js-program-symbol? (k val)) (and (js-own-name? k) (!= (str-byte k 1) '#')))
(def (js-goes-along? (t val) p) (if (js-program-symbol? (place-key t p)) (not (js-covered? t p)) (not (js-hidden? t p))))
;; The link that each function's prototype begins with.
(def (js-maker-link? (t val) (key val))
  (and (= key (loadv ROOTS R-MAKER))
    (let (f (field-get t key)) (and (function-object? f) (> (size-of f) 16) (table? (loadv f 16)) (= (field-get (loadv f 16) (js-prototype)) t)))))
;; What an array, an error, a pattern or a function has from its maker.
(def (js-never-shown? (t val) (k val)) (or (js-own-name? k) (js-maker-link? t k) (and (= k (js-length)) (or (js-any-array? t) (= (meta-of t) (loadv ROOTS R-GIVEN-PROTO)) (typed? (list-for t)))) (and (str? k) (!= (meta-of t) (loadv ROOTS R-OBJECT-PROTO)) (js-made-with? t k))))
(rare (js-made-with? (t val) (k val)) (or (and (or (= k (js-prototype)) (= k (js-length))) (js-comes-from t (loadv ROOTS R-FUNCTION-PROTO))) (and (or (= k (name-of "message")) (= k (name-of "stack"))) (js-comes-from t (loadv ROOTS R-ERROR-PROTO))) (and (= (meta-of t) (loadv ROOTS R-REGEXP-PROTO)) (>= (place-of (js-re-layout) k) 0))))
(def (js-hidden-by-mark? (t val) p) (let (m (place-of (layout-of t) (js-hidden-key))) (and (>= m 0) (let (i (- p (listed t)) to (place-value t (+ m (listed t)))) (and (>= i 0) (<= i (if (int? to) (max m (- (int-of to) 1)) m)))))))
(def (js-own-holder (x val)) val (if (table? x) x (function-object? x) (js-home x) (val 0)))
(rare (js-keys-copied (t val) (x val) (keys val)) (rec go (i 0) (if (< i (js-size keys)) (let (k (js-key (js-at keys i))) (do (raw-set t k (js-told x (lua-index x k))) (go (+ i 1)))))))
(closed (js-copy-fields (f val) (t val) (x val)) val
  (let (o (js-own-holder x))
    (if (!= o 0) (rec go (i 0) (let (p (next-place o i)) (if (>= p 0) (do (if (and (not (table? (place-key o p))) (js-goes-along? o p)) (raw-set t (place-key o p) (js-told x (place-value o p)))) (go (+ p 1)))))))
    (if (and (!= o 0) (js-proxy? o)) (js-keys-copied t x (js-keys f x x (int-word 4))))
    (if (js-any-array? o) (raw-set t (js-length) (val 0))) t))
(closed (js-fields-of (f val) (x val)) val (if (= x 0) (fails "cannot destructure undefined") (js-copy-fields f (js-instance (loadv ROOTS R-OBJECT-PROTO) (val 0)) x)))
;; THERE, BUT UNDEFINED. What `new` makes begins with the names of the one before it (js-settled), so there a name that holds nothing was perhaps never given.
;; The names that constructors give in any case are noted as the program is read: one of those is there.
(def SURE-BITS 4096)
(def (sure-place (k val)) (+ (int (loadv ROOTS R-SURE)) BYTES (>> (name-bit k) 3)))
(def (sure-name (k val)) (let (p (sure-place k)) (store1 p 0 (| (load1 p 0) (<< 1 (& (name-bit k) 7))))))
;; The names that get `undefined` in so many words have a bit as well, behind those: where one of them is there, what t inherits under it is hidden.
(def UNDEFINED 512)
(def (undefined-place (k val)) (+ (sure-place k) UNDEFINED))
(def (undefined-next p (k val)) (if (and (= (load4 p 0) 0x65646e75) k) (let (p (undefined-place k)) (store1 p 0 (| (load1 p 0) (<< 1 (& (name-bit k) 7)))))))   ; `unde`
(def (undefined-said? (k val)) (& (>> (load1 (undefined-place k) 0) (& (name-bit k) 7)) 1))
(def (hidden-at? (t val) (k val)) (and (str? k) (undefined-said? k) (hides? t k)))
(rare (hides? (t val) (k val)) (and (table? t) (let (p (place-of (layout-of t) k)) (if (and (< p 0) (afar? t)) (hides-afar? t k) (and (>= p 0) (js-holds-nothing? t p))))))
(rare (hides-afar? (t val) (k val)) (hides? (afar-of t) k))
(closed (js-holds-nothing? (t val) i)
  (let (k (at (keys-of (layout-of t)) i) m (meta-of t))
    (and (!= k 0) (str? k) (or (= m 0) (= m (loadv ROOTS R-OBJECT-PROTO)) (& (>> (load1 (sure-place k) 0) (& (name-bit k) 7)) 1)))))
;; Has t itself the field k?
;; An array has all up to its length, unless it was made longer than what was put there.
(def (js-filled? (t val)) (and (js-any-array? t) (not (list-says? t HOLES))))
(def (js-holed (f val) (a val)) val (do (note-in-list a HOLES) a))
(def (js-gap (f val) (self val) (o val) (k val)) val (lua-bool (= (js-has-nowhere o k) FALSE)))
(def (js-full (f val) (self val) (a val)) val (do (if (and (js-any-array? a) (list-says? a HOLES)) (let (l (list-of a)) (store4 l 12 (& (load4 l 12) (^ HOLES -1))))) a))
(def (js-has? (t val) (k val)) (or (!= (raw-get t k) 0) (and (int? k) (js-filled? t) (u< (int-of k) (js-size t))) (and (not (int? k)) (hides? t k))))
(rare (js-has-nowhere (x val) (k val)) val
  (let (o (js-own-holder x) k (js-key k))
    (if (= o 0) (fails "Cannot use 'in' operator to search for a key in what is no object")
      (rec go (o o) (if (= o 0) (val FALSE) (js-proxy? o) (lua-bool (js-truth-of (proxy-asked o "has" (js-key-text k k)))) (js-has? o k) (val TRUE) (go (meta-of o)))))))
;; `x instanceof t` in a program that says `hasInstance`: t may answer itself.
(def (js-has-instance (f val) (t val) (x val)) val
  (let (k (name-of "\shasInstance") h (if (js-nullish? t) (val 0) (js-told t (lua-index t k))))
    (lua-bool (if (js-nullish? h) (js-is x (if (js-nullish? t) t (lua-index t (js-prototype)))) (!= 0 (lua-truth (lua-first (lua-call-2 h t x))))))))
(def (js-within (f val) (x val) (k val)) val (let (v (if (js-nullish? x) (val 0) (lua-index x k))) (if (or (= v 0) (js-block? v)) (js-has-nowhere x k) (val TRUE))))
(def (js-drop-field (f val) (t val) (k val)) val (do (key-goes t (js-key k)) t))
(def (js-proto-given (f val) (t val) (p val)) val (do (if (table? p) (meta-set t p)) t))
;; The key that a value is: a text of digits is a number.
(closed (js-key (k val)) val
  (if (not (str? k)) (if (number? k) k (js-key (named (js-text k 0))))
    (digit-text? k) (let (k (flat k) n (text-number k)) (if (and (int? n) (str-same (int-text (int-of n)) k)) n k)) (flat k)))

(closed (js-key-of (f val) (t val) (k val)) val
  (if (js-nullish? t) (no-field t (str-text "undefined") 0) (key-of k)))

;; CLASSES
(closed (js-statics (f val) (c val) (p val)) val
  (if (function-object? p) (do (meta-set (js-home c) (js-home p)) c) (fails "class extends value is not a constructor")))
(def (js-above (f val) (x val)) val (if (table? x) (meta-of x) (val 0)))
(closed (js-new-target (f val) (this val)) val
  (if (and (!= this 0) (= this (loadv ROOTS R-FRESH-THIS))) (do (store8 ROOTS R-FRESH-THIS 0) (let (m (js-maker-of f this)) (if m m TRUE))) (val 0)))
(def (js-maker-of (f val) (x val)) val (if (= x 0) x (js-read x (name-of "constructor"))))
(def (js-iterator-key) val (name-of "\siterator"))
;; PRIVATE FIELDS. KEY is a table that the class has made for itself, under which an object of it keeps a table of what the class alone may see.
(rare (js-private-wrong) val (thrown (js-error-object (loadv ROOTS R-TYPE-ERROR-PROTO) (str-text "private field receiver is invalid"))))
(closed (js-private-method-write (f val) (x val) (key val)) val
  (thrown (js-error-object (loadv ROOTS R-TYPE-ERROR-PROTO) (str-text "private method is not writable"))))
(closed (js-private-init (f val) (x val) (key val)) val
  (let (o (js-own-holder x) p (if (= o 0) o (field-get o key))) (if (= o 0) (js-private-wrong) (table? p) p (let (p (new-table)) (do (raw-set o key p) p)))))
(closed (js-private-cell (f val) (x val) (key val)) val
  (let (o (js-own-holder x) p (if (= o 0) o (field-get o key))) (if (table? p) p (js-private-wrong))))
(closed (js-private-in (f val) (x val) (key val)) val
  (let (o (js-own-holder x)) (if (= o 0) (js-private-wrong) (table? (field-get o key)) TRUE FALSE)))
