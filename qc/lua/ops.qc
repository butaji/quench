;; LUA'S OPERATIONS: the functions that stand as ops in the rows of a Lua program. They come first in the program, so their numbers go on right
;; behind the core's. Each one says what is common; all else is a rule of rules.qc.

;; numbers: small whole ones and floats go first, all else through `arith`
(def A-ADD 0) (def A-SUB 1) (def A-MUL 2) (def A-MOD 3) (def A-IDIV 4) (def A-DIV 5) (def A-POW 6)
(def A-BAND 7) (def A-BOR 8) (def A-BXOR 9) (def A-SHL 10) (def A-SHR 11) (def A-UNM 12) (def A-BNOT 13) (def A-USHR 14)
(def (ints? (a val) (b val)) (and (int? a) (int? b)))
(rare (js-add-str (a val) (b val)) val (if JS (str-added (js-as-text (js-plain-any a)) (js-as-text (js-plain-any b))) (val 0)))
(quiet (js-times-float a b) val (if JS (num-val (f* (float a) (float b))) (val 0)))
(quiet (js-mod-plain (a val) (b val)) val (if JS (num-val (rest-of (js-float a) (js-float b))) (val 0)))
(rare (js-mod-other (a val) (b val)) val (if JS (num-val (rest-of (as-float a) (as-float b))) (val 0)))
(rare (js-bit-sum-other (a val) (b val)) (if JS (js-bits-in (lua-add a b)) 0))
(rare (js-number-other (x val)) val
  (if JS (let (v (js-plain x)) (if (and (str? v) (js-symbol-text? v)) (js-type-fails "Cannot convert a Symbol value to a number") (js-number-plain v))) x))
;; One call for all that is no number, so that an operation stays small enough to be opened where it stands: an object is asked for its plain value behind it.
(given BIGS 8)   ; does the program name numbers of any size?
(def (bigs?) (and JS (!= (facts-say F-BIG (val 0) (val 0)) 0)))
;; What such a program reckons has operations of its own (js/bigint.qc), so the usual ones don't ask for them. Comparisons do, behind all usual ways.
(def (big-among? (a val) (b val)) (and (bigs?) (not (and (number? a) (number? b)))))
(rare (js-mixed op (a val) (b val)) val
  (if JS (if (or (js-object? a) (js-object? b)) (js-mixed-plain op (js-plain a) (js-plain b)) (js-mixed-plain op a b)) (val 0)))
(def (js-mixed-here op (a val) (b val)) val (if (js-no-objects? a b) (js-mixed-plain op a b) (js-mixed op a b)))
(quiet (js-mixed-plain k (a val) (b val)) val (num-val (num-op k (js-float a) (js-float b))))
(rare (js-add-mixed (a val) (b val)) val
  (if JS (if (or (js-object? a) (js-object? b)) (let (x (js-plain-any a) y (js-plain-any b)) (if (or (str? x) (str? y)) (str-added (js-as-text x) (js-as-text y)) (js-mixed-plain A-ADD x y))) (js-mixed-plain A-ADD a b)) (val 0)))
;; Two numbers of known forms, or what is seldom: no form is asked for twice.
(def (fractions-op k (x num) (y num)) val (num-val (num-op k x y)))
(def (numbers-op k (a val) (b val)) val
  (if (float? a) (if (float? b) (fractions-op k (num-of a) (num-of b)) (small? b) (fractions-op k (num-of a) (float (int48 b))) (js-mixed-here k a b))
    (and (small? a) (float? b)) (fractions-op k (float (int48 a)) (num-of b))
    (js-mixed-here k a b)))
(rare (js-whole-plus a (x num)) val (num-val (f+ (float a) x)))
(def (js-add-other (a val) (b val)) val
  (if (and (str? a) (str? b)) (str-added a b) (or (str? a) (str? b)) (js-add-str a b)
    (and (small? a) (float? b)) (js-whole-plus (int48 a) (num-of b)) (and (float? a) (small? b)) (js-whole-plus (int48 b) (num-of a))
    (js-no-objects? a b) (js-mixed-plain A-ADD a b)   ; neither is a text here
    (js-add-mixed a b)))
;; Where nobody can see the form of a and b, one question answers for both: what is no float gives no number (NaN), and so does the result.
(def (unseen? (a val) (b val)) (if (form-asked OF-FORMLESS a) 1 (form-asked OF-FORMLESS b) (float? a) 0))
;; In JavaScript a whole number and the same fraction are one value. So where a fraction is usual the sum is one on all ways, and no way joins that has another form.
(def (fraction? (a val) (b val)) (and JS (= (facts-say F-FRACTION a b) 1)))
(def (in-fractions k (a val) (b val)) val (num-val (num-op k (as-fraction a) (as-fraction b))))
;; `small?` is no question for a form: code made while the program runs keeps the way for whole numbers too, as both are the same value.
;; `undefined` (0) is taken for a fraction where nothing else can come but those two: what is counted with it is a NaN, which num-val tells from the word 0 (F-NIL-COUNTED).
(def (as-fraction (v val)) num (if (or (and JS (= (facts-say F-FLOAT-OR-NIL v v) 1)) (float? v)) (num-of v) (small? v) (float (int48 v)) (as-float v)))
(def (text? (v val)) (if (= (facts-say F-FLOAT-OR-NIL v v) 1) 0 (float? v) 0 (small? v) 0 (str? v)))
(def (lua-add (a val) (b val)) val
  (if (fraction? a b) (if (or (text? a) (text? b)) (js-add-str a b) (in-fractions A-ADD a b))
    (or (not JS) (ints? a b)) (arithmetic A-ADD a b)
    (unseen? a b) (let (x (f+ (num-of a) (num-of b))) (if (f<= x x) (num-val x) (js-add-other a b)))
    (and (float? a) (float? b)) (num-val (num-op A-ADD (num-of a) (num-of b)))
    (js-add-other a b)))
(rare (less-seldom (a val) (b val)) val
  (if (and JS (small? a) (float? b)) (num-val (f- (float (int48 a)) (num-of b)))
    (and JS (float? a) (small? b)) (num-val (f- (num-of a) (float (int48 b)))) (js-mixed-here A-SUB a b)))
(def (lua-sub (a val) (b val)) val
  (if (fraction? a b) (in-fractions A-SUB a b)
    (and JS (not (ints? a b)))
      (if (unseen? a b) (let (x (f- (num-of a) (num-of b))) (if (f<= x x) (num-val x) (less-seldom a b)))
        (numbers-op A-SUB a b))
    (arithmetic A-SUB a b)))
(def (lua-mul (a val) (b val)) val (times 1 a b))
(rare (times-seldom (a val) (b val)) val
  (if (and JS (ints? a b)) (js-times 1 (int-of a) (int-of b))
    (and JS (small? a) (float? b)) (num-val (f* (float (int48 a)) (num-of b)))
    (and JS (float? a) (small? b)) (num-val (f* (num-of a) (float (int48 b)))) (js-mixed-here A-MUL a b)))
;; SIGNED says whether a nought has a sign, and whether a long step of the interpreter asks: only that has room for a whole number times a fraction.
(def IN-A-STEP 2)
(def SHORT-FACTOR (<< 1 23))   ; the product of two such is a whole number of 48 bits, and its nought has no sign
(def (times signed (a val) (b val)) val
  (if (fraction? a b) (in-fractions A-MUL a b)
    ;; Of numbers that nothing is known of, short whole ones are told by one test; all others than fractions are seldom, as is nought.
    (and JS (unseen? a b))
      (let (i (int48 a) j (int48 b))
        (if (u< (| i j) SHORT-FACTOR) (int-word (* i j))
          (and (= signed IN-A-STEP) (small? a)) (if (float? b) (num-val (f* (float i) (num-of b))) (times-seldom a b))
          (let (x (f* (num-of a) (num-of b))) (if (f<= x x) (num-val x) (times-seldom a b)))))
    (and JS (ints? a b)) (js-times signed (int-of a) (int-of b))
    (and JS (small? a) (float? b)) (num-val (f* (float (int48 a)) (num-of b)))
    (and JS (float? a) (float? b)) (num-val (num-op A-MUL (num-of a) (num-of b)))
    JS (js-mixed-here A-MUL a b)
    (arithmetic A-MUL a b)))
(def (lua-div (a val) (b val)) val
  (if (and (not JS) (unseen? a b))
      (let (x (f/ (num-of a) (num-of b)))
        (if (f<= x x) (num-val x) (ints? a b) (num-val (f/ (float (int-of a)) (float (int-of b)))) (arith-here A-DIV a b)))
    (or JS (and (float? a) (float? b))) (num-val (f/ (as-float a) (as-float b)))
    (ints? a b) (num-val (f/ (float (int-of a)) (float (int-of b))))
    (arith-here A-DIV a b)))
(def (lua-mod (a val) (b val)) val
  (if (and (ints? a b) (> (int-of b) 0))
    (if (or (not JS) (>= (int-of a) 0)) (let (r (mod-of (int-of a) (int-of b))) (if JS (int-word r) (int-val r)))
      (let (r (% (int-of a) (int-of b))) (if (= r 0) (js-mod-plain a b) (int-word r))))
    JS (if (js-no-objects? a b) (js-mod-plain a b) (js-mod-other a b))
    (mod-other a b)))
(closed (mod-other (a val) (b val)) val (if (float-among? a b) (num-val (float-mod (to-num a) (to-num b))) (arith-here A-MOD a b)))
(def (float-among? (a val) (b val)) (if (float? a) (number? b) (float? b) (number? a) 0))
(def (lua-pow (a val) (b val)) val (if (or JS (float-among? a b) (ints? a b)) (num-val (power-of (if JS (as-float a) (to-num a)) (if JS (as-float b) (to-num b)))) (arith-here A-POW a b)))
(def (lua-idiv (a val) (b val)) val
  (if (and (ints? a b) (!= (int-of b) 0) (!= (int-of b) -1)) (int-val (idiv-of (int-of a) (int-of b))) (arith-here A-IDIV a b)))
(def (lua-band (a val) (b val)) val (bitwise A-BAND a b))
(def (lua-bor (a val) (b val)) val (bitwise A-BOR a b))
(def (lua-bxor (a val) (b val)) val (bitwise A-BXOR a b))
(def (lua-shl (a val) (b val)) val (bitwise A-SHL a b))
(def (lua-shr (a val) (b val)) val (bitwise A-SHR a b))
(def (lua-unm (a val)) val (arithmetic A-UNM a a))
(def (lua-bnot (a val)) val (bitwise A-BNOT a a))
;; text and size
(def (lua-concat (a val) (b val)) val (finalizers-first) (then-made (if (and (str? a) (str? b)) (str-join a b) (do (at-this-row) (concat-other a b)))))
(closed (concat-other (a val) (b val)) val
  (let (x (text-of a) y (text-of b))
    (if (and (!= x 0) (!= y 0)) (str-join x y)
      (let (m (either-method a b "__concat"))
        (if (!= m 0) (meta-call-2 m a b) (blames "attempt to concatenate a " (if (= x 0) a b) " value" (!= x 0)))))))
(rare (len-other (v val) row) val
  (from-row! row)
  (let (m (method-named v (loadv ROOTS R-LEN)))
    (if (!= m 0) (lua-first (lua-call-2 m v v)) (table? v) (int-val (border-of v)) (blames "attempt to get length of a " v " value" 0))))
(def (lua-len (v val)) val
  (if (str? v) (int-val (str-len v))
    (if (= (facts-say F-META (val -1) v) 0) (table? v) (bare? v)) (int-val (count-known v))
    (len-other v (this-row))))
;; The method that a table may have for operation OP, 0: there is none.
(def (method-for op)
  (case op lua-index "__index" lua-set-index "__newindex" lua-add "__add" lua-sub "__sub" lua-mul "__mul" lua-div "__div" lua-mod "__mod" lua-pow "__pow" lua-idiv "__idiv" lua-band "__band" lua-bor "__bor"
    lua-bxor "__bxor" lua-shl "__shl" lua-shr "__shr" lua-unm "__unm" lua-bnot "__bnot" lua-concat "__concat" lua-len "__len" lua-eq "__eq" lua-ne "__eq" lua-lt "__lt" lua-le "__le" lua-close-vars "__close" 0))
;; truth: 0 or not
(def (lua-truth (v val)) (if (= v 0) 0 (= v FALSE) 0 JS (js-truth v) 1))
(closed (plain-add-if (c val) (k val) (x val)) val (if (lua-truth c) (lua-add x k) x))
(def (lua-add-if (c val) (k val) (x val)) val
  (if (int? x)
      (if (int? k)
          (if (= (facts-say F-BOOL c c) 1)
              (int-val (+ (int-of x) (* (- FALSE c) (int-of k))))
              (int-val (+ (int-of x) (& (- (| (= c 0) (= c FALSE)) 1) (int-of k)))))
          (plain-add-if c k x))
      (plain-add-if c k x)))
(def (lua-flip t) (= t 0))
(def (lua-not (v val)) (lua-flip (lua-truth v)))
(def (lua-bool t) val (val (if t TRUE FALSE)))
(def (lua-some (v val)) (!= v 0))
(def (one-letter? (s val)) (= (load4 s 8) 1))     ; there is one text for each letter
(def (plain-eq? (v val))
  (if (object-word? v)
      (and (= (load1 v 0) K-STR) (one-letter? v))
    (or (js-nullish? v) (= (tag-of v) T-BOOL))))
;; In JavaScript most of what is compared is no number. `small?` is no question for a form, so no loop waits for one here; a literal on the right settles it first.
(def (both-whole? (a val) (b val)) (if JS (and (small? b) (small? a)) (ints? a b)))
(def (lua-eq (a val) (b val))
  (if (words-or-nil? a b) (= a b)
    (both-whole? a b) (= (int-of a) (int-of b))
    ;; facts say that it is no object, so it costs nothing to ask first
    (and (number-or-plain? a) (float? a) (float? b)) (f= (num-of a) (num-of b))
    (= a b) (not (nan-word? a))
    ;; A literal on the right can settle equality by identity alone.
    (str? b) (if (or (one-letter? b) (not (str? a))) 0 (str-same a b))
    (plain-eq? b) 0
    (and (not JS) (facts-say F-EQ-OR-META a a) (table? b) (table? a)) (and (not (and (plain-meta? a) (plain-meta? b))) (tables-equal a b))
    (raw-equal a b)))
(def (lua-ne (a val) (b val)) (lua-flip (lua-eq a b)))
;; == with a literal on the right that is equal to nothing but itself (plain-eq?).
(def (lua-same (a val) (b val)) (= a b))
(def (lua-other (a val) (b val)) (!= a b))
;; JavaScript's ==: two of one kind are told apart as by ===, null and undefined compare equal.
(def (js-eq (a val) (b val))
  (if (words-or-nil? a b) (= a b)
    (both-whole? a b) (= (int-of a) (int-of b))
    ;; What stands on the right is mostly the literal: then the value is the one test of a, and who branches on it knows a afterwards.
    (js-nullish? b) (js-nullish? a) (js-nullish? a) 0
    (or (and (number? a) (number? b)) (and (str? a) (str? b)) (and (table? a) (table? b))) (lua-eq a b)
    (and JS (big-among? a b)) (js-big-eq a b)
    (js-no-objects? a b) (js-eq-other a b)
    (js-eq-asked a b)))
(def (js-ne (a val) (b val)) (lua-flip (js-eq a b)))
;; An object is asked for its text. Of all others the numbers are compared.
(def (js-object? (v val)) (if (= (facts-say F-NO-OBJECT v v) 1) 0 (not (or (number? v) (str? v) (js-nullish? v) (= (tag-of v) T-BOOL) (big? v)))))
;; A way that is known to ask no object calls nothing of the program: what was known of memory in front of it holds behind it.
(def (js-no-objects? (a val) (b val)) (and JS (= (facts-say F-NO-OBJECT a a) 1) (= (facts-say F-NO-OBJECT b b) 1)))
(rare (js-eq-asked (a val) (b val)) (if JS (if (js-object? a) (if (js-object? b) (= a b) (js-eq-other (js-plain-any a) b)) (js-object? b) (js-eq-other a (js-plain-any b)) (js-eq-other a b)) 0))
(quiet (js-eq-other (a val) (b val))
  (if JS (if (and (str? a) (str? b)) (str-same a b) (or (js-nullish? a) (js-nullish? b)) (and (js-nullish? a) (js-nullish? b)) (f= (js-float a) (js-float b))) 0))
;; It has no metatable, or one that only says where to look on.
(def (plain-meta? (t val)) (let (m (meta-of t)) (or (= m 0) (= (meta-word m) (load8 INDEX-ONLY 0)))))
(rare (tables-equal (a val) (b val))
  (let (k (loadv ROOTS R-EQ) x (method-named a k) m (if (= x 0) (method-named b k) x)) (if (= m 0) 0 (lua-truth (meta-call-2 m a b)))))
(def (lua-lt (a val) (b val)) (if (ints? a b) (< (int-of a) (int-of b)) (and (float? a) (float? b)) (f< (num-of a) (num-of b)) (less a b "__lt")))
(def (lua-le (a val) (b val)) (if (ints? a b) (<= (int-of a) (int-of b)) (and (float? a) (float? b)) (f<= (num-of a) (num-of b)) (less a b "__le")))
;; tables, functions, cells
(def (or-missed (t val) (k val) (v val)) val (if (or v (= (facts-say F-META (val -1) t) 0) (= (facts-say F-HAS-INDEX k t) 0)) v (index-missed t k)))
(ahead (index-non-int (t val) (k val)) val
  (if (= (facts-say F-EXACT k k) 1)
    (let (w (whole-of k)) (or-missed t w (integer-far t w)))
    (let (p (home-place t k))
      (if p (or-missed t k (field-at t k p))
        (and JS (odd-key? k)) (index-by-key t k)
        (if (and JS (= (layout-of t) (loadv ROOTS R-RE-LAYOUT)) (= (meta-of t) (loadv ROOTS R-REGEXP-PROTO)))
          (let (proto (loadv ROOTS R-REGEXP-PROTO) q (home-place proto k))
            (if q (or-missed proto k (field-at proto k q)) (index-away t k)))
          (index-away t k))))))
;; In JavaScript "3" is 3, and what is no text stands for its text.
(def (odd-key? (k val)) (or (not (str? k)) (digit-text? k)))
(rare (index-by-key (t val) (k val)) val (let (key (js-key k)) (if (int? key) (lua-index t key) (index-away t key))))
;; Known only as one of several, the table is asked. Such a list has all its bytes from the start.
(def (bool-list? (t val) known) (or (= known -2) (and (= known -3) (bool-list-slow? t))))
(def (base-0-list? (t val) known) (or (= known -5) (and (= known -6) (base-0-slow? t))))
(def (bool-list-set (t val) (k val) (v val)) (store1 (+ (int (list-of t)) (list-index k)) 16 (= v TRUE)))
(def (bool-list-get (t val) (k val) known) val
  (if (int? k)
    (let (i (if (base-0-list? t known) (int-of k) (list-index k)) list (list-of t))
      (or-missed t k
        (if (u< i (list-count-known t list))
          (told (under-key ELEMENT)
            (if (bool-list? t known)
              (val (- FALSE (& (load1 (+ (int list) i) 16) 1)))
              (at list (+ i 1))) t)
          (outside-list t k i))))
    (index-non-int t k)))
(def (index-known (t val) (k val) known) val
  (if (as-number? known) (number-at t known)
    (< known -1) (bool-list-get t k known)
    (or-missed t k (if known (field-at t k known) (val 0)))))
;; A typed array isn't as the example said. Live code leaves for that, so what is read stays a number there.
(rare (view-missed (t val) (k val)) val (or-missed t k (integer-far t k)))
(rare (view-set-missed (t val) (k val) (v val)) (let (list (list-for t)) (set-in t k v list (load4 list 8) 0)))
(def (no-base? (t val)) (if JS (js-nullish? t) (= t 0)))
(def (lua-index (t val) (k val)) val
  (if (not (table? t))
    (if (and JS (not (int? k)) (str? t) (= k (js-length))) (int-word (units t))
      (let (one (if (not (no-base? t)) (facts-say F-STR-METHOD k t) -1)) (if (!= one -1) (val one) (do (at-this-row) (beyond-index t k)))))
    (let (known (facts-say F-PLACE k t))
      (if (and JS (= (facts-say F-DENSE k t) 1)) (int-word (load4 (list-of t) 8))
        (!= known -1) (index-known t k known)
        (int? k) (let (i (list-index k) list (if JS (list-for t) (list-of t)) view (if JS (view-known list) 0))
                   (if (and JS (> view 0)) (if (view-is? list i view) (view-read-in list i view) (view-missed t k))
                   (or-missed t k (if (u< i (list-count-known t list)) (told (under-key ELEMENT) (at list (+ i 1)) t) (and JS view (typed? list)) (typed-get list i) (outside-list t k i)))))
        (index-non-int t k)))))
;; A name remembers shared layouts only. Slot numbers fit in two bytes (MOST-SHARED).
;; Direct layout at 8, slot at 16. Inherited layout at 24, class at 18, method cell at 32.
;; Link the site first. Word 40 holds the next site + 1 in its low 48 bits and the class with no fallback for a nil slot in its high 16.
;; Where texts were met, 24 holds MET-TEXTS instead: the class is that of their metatable.
;; Byte 20 counts learning attempts. Byte 21 holds the slot type at the last match.
;; A shared layout only widens, so an older type can only send more writes through set-learnt.
(def SITE-WORDS 7)
(def LEARNS 16)
(def MET-TEXTS 1)
(def MET-FUNCTIONS 5)       ; in JavaScript, functions that keep nothing of their own
(def (name-place (t val) (k val)) (if (not (table? t)) 0 (let (l (layout-of t)) (if (own? l) 0 (let (p (home-place t k)) (if p p (+ 1 (place-of l k))))))))
;; A layout whose tables have no word for a metatable is never remembered: what a site finds there needs no look at that.
(def (met-there site at) (let (w (load8 site at)) (if (= w NOTHING-MET) 0 w)))
;; In JavaScript a function keeps what is stored on it in a table of its own. A site that has met one has this bit in what it remembers, and looks there.
(def OF-FUNCTION 4)     ; a bit that NOTHING-MET lacks: a site that knows only a class isn't asked about functions first
(def (owner-of (t val)) val (if (and JS (function-object? t)) (let (h (loadv t 16)) (if (= h 0) t h)) t))
;; The slots of some tables stand outside of them. What a site remembers of these has this bit, which their word doesn't: so whoever finds the same word knows that
;; the slots stand in the table, and asks no more.
(def OUTSIDE OF-FUNCTION)   ; not in JavaScript: most tables have them outside there, and the word is asked
(def (same-says-in? word) (or (not JS) (>= word 0)))
(def (as-met w) (if (and (not JS) (< w 0)) (| w OUTSIDE) w))
(def (met-word met) (& met (- -1 OUTSIDE)))
(def (met-as (t val) (o val)) (if (and JS (!= o t)) OF-FUNCTION 0))
(def (site-layout site) (met-word (& (met-there site 8) LOW-48)))
;; Record the offset from the table or the outside block. Shape facts use the logical slot.
(def (site-prefix word) (if (>= word 0) (>> INSIDE 3) 0))
(def (site-place site) (max 0 (- (load2 site 16) (site-prefix (load8 site 8)))))
(def (site-base (o val) w) (if (>= w 0) (int o) (int (loadv o FIRST-SLOT))))
(closed (remember-name site (t val) p as)
  (if (= (inside t) INSIDE)
    (let (w (| (layout-word t) as))
      (store8 site 8 (as-met w)) (store2 site 16 (+ p (site-prefix w))) (store1 site 21 (site-type site (layout-of t) p)))))
;; The name of a site gave table t its own function. If the first ALIKE times it is the same table, that is one of its kind, as modules are, and gets a layout
;; of its own. The table of globals is one of its kind from the start. Until then word 32 holds the table and how often, and the site remembers nothing: 1 says so.
(def ALIKE 7)
(rare (alike-so-far? site (t val) p)
  (let (l (layout-of t) w (load8 site 32))
    (if (or (not (block-on B-CLASSES)) (!= (inside t) INSIDE) (>= p MOST-FIXED) (fixed? l p)) 0
      (load8 l 80) (do (fixed! l p) 0)
      (or (met-there site 8) (met-there site 24) (= w 1)) 0
      (and w (!= (& w -8) (int t))) (do (store8 site 32 1) 0)
      (and (< (& w 7) ALIKE) (or (load8 l 88) (!= t (loadv ROOTS R-GLOBALS)))) (do (store8 site 32 (+ (| w (int t)) 1)) 1)
      (let (n (keys-count l) r (layout-copy l n (max n 4) 0)) (do (store8 site 32 0) (store8 r 8 (load8 l 8)) (layout-set t r) (fixes t r) 0)))))
(closed (fixes (t val) (l val))
  (rec go (p (min (keys-count l) (- MOST-FIXED 1)))
    (if p (do (if (let (v (loadv (slot-at t p) 0)) (if (and JS (!= v 0) (= t (loadv ROOTS R-GLOBALS))) (or (function-object? v) (not (varies? p))) (function-object? v)))
                (do (fixed! l p)
                    (if (and (<= p SHAPED) (!= (load8 l 72) -1)) (store8 l 72 (& (load8 l 72) (^ (<< ANY-SHAPE (shape-at p)) -1))))))
              (go (- p 1))))))
;; In a class nothing fits, nor as an __index: a write there may end what others count on.
(def (site-type site (l val) p) (if (or (load8 l 80) (= (loadv site 0) (loadv ROOTS R-INDEX)) (= (loadv site 0) (loadv ROOTS R-NEWINDEX))) 0 (slot-type l p)))
;; A layout match gives the base of the slots. Only a table can hold a layout
;; address at 8, but the tagged address of outside slots can also be a boxed integer.
(def (matched-base (t val) word)
  (if (and (object-word? t) (= (load8 t 8) word))
    (if (>= word 0) (int (known-as K-TABLE t))
      (= (load1 t 0) K-TABLE) (int (known-as K-SLOTS (loadv t FIRST-SLOT))) 0) 0))
(def (site-slot base site) (+ base (<< (load2 site 16) 3)))
(def (stands-outside? (t val) word) (and (not JS) (& word OUTSIDE) (object-word? t) (= (load8 t 8) (^ word OUTSIDE)) (= (load1 t 0) K-TABLE)))
(def (met-base (t val) word)
  (if JS (matched-base t word) (and (object-word? t) (= (load8 t 8) word)) (int (known-as K-TABLE t)) (stands-outside? t word) (int (known-as K-SLOTS (loadv t FIRST-SLOT))) 0))
;; Written out: where both ways to the slots meet, x86-64 needs an instruction more in the usual one to say where they are.
(def (lua-index-at (t val) site) val
  (let (word (load8 site 8))
    (if (and (not JS) (= (facts-say F-OUTSIDE (val site) t) 1))
        (if (stands-outside? t word) (slot-met t (int (known-as K-SLOTS (loadv t FIRST-SLOT))) site) (index-behind t site))
      (and (object-word? t) (= (load8 t 8) word))
        (if (same-says-in? word) (slot-met t (int (known-as K-TABLE t)) site)
          (do (seldom word) (= (load1 t 0) K-TABLE)) (slot-met t (int (known-as K-SLOTS (loadv t FIRST-SLOT))) site)
          (index-behind t site))
      (and JS (& word OF-FUNCTION)) (index-on-function t site (met-word word))
      (and (= (facts-say F-TURN t t) -1) (do (seldom t) (of-class-met? t site))) (class-slot t site)
      (do (seldom word) (stands-outside? t word)) (slot-met t (int (known-as K-SLOTS (loadv t FIRST-SLOT))) site)
      (= (facts-say F-TURN t t) -1) (do (seldom t) (from-class t site 0))
      (= (facts-say F-ALL-KINDS (val site) t) 2) (index-second t (following-site site) site)
      (index-behind t site))))
(def (index-second (t val) s site) val
  (let (word (load8 s 8))
    (if (and (object-word? t) (= (load8 t 8) word))
      (if (same-says-in? word) (slot-met t (int (known-as K-TABLE t)) s)
        (do (seldom word) (= (load1 t 0) K-TABLE)) (slot-met t (int (known-as K-SLOTS (loadv t FIRST-SLOT))) s)
        (index-behind t site))
      (index-behind t site))))
(closed (index-on-function (t val) site word) val
  (let (o (owner-of t) base (matched-base o word)) (if base (slot-met o base site) (index-behind t site))))
(late (slot-met (t val) base site) val
  (let (v (told (+ site 6) (loadv (site-slot base site) 0) t))
    (if v (told (+ site 2) v t)
      (do (seldom t) (or (= (facts-say F-META (val 0) t) 0) (let (usual (facts-say F-USUAL (val site) v)) (and (!= usual 1) (do (if (= usual -1) (nil-met! site)) (empty-behind? t site)))))) (val 0)
      (nameless t site))))
;; Nil, a new field, or something that is no table was met at this name.
(def NIL-MET 64) (def UNUSUAL 32)
;; Live code asks no more for nil than that it is met there once; after that it knows nil where nothing stands behind the object.
(def (nil-met! site) (store1 site 20 (| (load1 site 20) NIL-MET)))
(def (unusual! site) (store1 site 20 (| (load1 site 20) UNUSUAL)))
(def (index-of-meta (m val)) val
  (if (or JS (= m 0)) m (= (meta-word m) (load8 INDEX-ONLY 0)) (loadv m FIRST-SLOT) (index-in m)))
(rare (index-in (m val)) val
  (let (k (loadv ROOTS R-INDEX) l (meta-layout m))
    (if (key-at? l k INDEX-HOME)
      (do (if (and (= (keys-count l) 1) (>= (meta-word m) 0) (not (own? l))) (store8 INDEX-ONLY 0 l)) (loadv (slot-at m INDEX-HOME) 0))
      (slot-get (hash-slot m k)))))
;; Do the sites still say what they said when this code was made?
(def (stands?) (let (turn (facts-say F-TURN (val 0) (val 0))) (or (= turn -1) (= (- turn 1) (load8 TURN 0)))))
(def (meets-text? (t val) site) (and (= (load8 site 24) MET-TEXTS) (str? t) (stands?)))
(def (lua-index-inherited (t val) site) val
  (if (and (= (load8 site 24) MET-TEXTS) (!= (facts-say F-TURN t t) -1))
    (if (meets-text? t site) (class-slot t site) (index-learnt t site))
    (let (more (if JS (facts-say F-ALL-KINDS (val site) t) 0))
      (if (> more 0) (told (+ site 5) (if (object-word? t) (from-class t site more) (index-newer t site more)) t) (from-class t site 0)))))
;; Kinds that take turns: their order says nothing any more, so code asks for each of them in place. 1: as many have been met as sites are made for, 3 or 4: two or three, and
;; what comes beside them leaves, so behind the question an object of one of them is known. A call that follows opens the methods of all (site + 5).
;; Kinds that came one after the other, as while objects grow, take no turns: there the code made for the first leaves, and knows what it reads.
(def (all-kinds? site n) (if (= n KINDS) 1 (and (following-site site) (!= (load8 (following-site site) 24) NOTHING-MET)) (all-kinds? (following-site site) (+ n 1)) (> n 1) (+ n 1) 0))
;; What the sites behind the first say of T: one call, so that a place where a method is read grows by nothing.
(closed (from-more (t val) site) val
  (let (o (if (object-word? t) (owner-of t) (val 0)) w (if (table? o) (layout-word o) 0))
    (rec go (s (following-site site))
      (if (or (not s) (not w)) (index-learnt t site)
        (and (= w (load8 s 24)) (= (class-in o) (load2 s 18))) (loadv (load8 s 32) 0)
        (go (following-site s))))))
(def (class-slot (t val) site) val (told (+ site 4) (loadv (load8 site 32) 0) t))
(def (of-class-met? (t val) site) (and (matched-base t (load8 site 24)) (= (class-in t) (load2 site 18)) (stands?)))
;; MORE: whether the sites behind are asked before what learns.
(def (from-class (t val) site more) val
  (if (of-class-met? t site) (class-slot t site)
      (and JS (!= (load8 site 24) NOTHING-MET) (& (load8 site 24) OF-FUNCTION) (behind-function? t site) (stands?)) (class-slot t site)
      (and JS more (of-class-met? t (following-site site))) (class-slot t (following-site site))
      (and JS more (!= more 3) (of-class-met? t (following-site (following-site site)))) (class-slot t (following-site (following-site site)))
      (and JS (= more 1) (of-class-met? t (following-site (following-site (following-site site))))) (class-slot t (following-site (following-site (following-site site))))
      (and JS more) (index-newer t site more)
    (index-learnt t site)))
;; A kind that comes third or fourth, each of its own name: what has left for the second once says nothing of these.
(def (index-newer (t val) site more) val (case more 3 (index-third t site) 4 (index-fourth t site) (index-fifth t site)))
(rare (index-fifth (t val) site) val (from-more t site))
(rare (index-third (t val) site) val (index-learnt t site))
(rare (index-fourth (t val) site) val (index-learnt t site))
(def (behind-function? (t val) site) (let (o (owner-of t)) (and (matched-base o (met-word (load8 site 24))) (= (class-in o) (load2 site 18)))))
(rare (index-behind (t val) site) val (lua-index-inherited t site))
;; Open at each reader: a call here would end what compiled code knows, for each nil that ends a list.
(def (empty-behind? (t val) site)
  (let (c (load2 site 46)) (or (and c (= c (class-in t)) (stands?)) (bare-table? t))))
;; What the class has under the name of a slot that holds nothing yet is learnt too: a new object has all slots that those before it got in the end.
(rare (nameless (t val) site) val
  (if (and JS (= (as-met (load8 site 24)) (load8 site 8)) (= (load2 site 18) (class-in t)) (stands?)) (loadv (load8 site 32) 0) (nameless-learnt t site)))
(closed (nameless-learnt (t val) site) val
  (let (k (loadv site 0) v (do (nil-met! site) (index-missed t k)))
    (do (if (and (= v 0) (more-learnt? site)) (behind-learnt t site k 0 0)) (if (and JS (!= v 0) (more-learnt? site)) (behind-learnt t site k 1 0)) v)))
(def (more-learnt? site) (let (n (load1 site 20)) (and (< (& n (- UNUSUAL 1)) LEARNS) (do (store1 site 20 (+ n 1)) 1))))
(def (counted! site) (if (not (load8 site 40)) (do (store8 site 40 (+ (load8 SITES 0) 1)) (store8 SITES 0 site))))
;; Looks for name k in the classes behind t. Each of them is counted on from now on, up to the one that has it. ABSENT says that t's layout has no such name.
(def MOST-BEHIND 8)
(rare (behind-learnt (t val) site (k val) absent as)
  (if (block-on B-CLASSES)
    (let (first (class-wanted t))
      (rec go (h t c first i 0)
        (if (= c 0) (if absent (cell-learnt t site first (cell-for first k (val 0)) as) (do (counted! site) (store2 site 46 first)))
          (or (= c NO-CLASS) (= i MOST-BEHIND) (not (relied c))) 0
          (let (h (index-of-meta (meta-of h)) own (if (table? h) (class-made h 80) NO-CLASS))
            (if (or (= own NO-CLASS) (not (relied own))) 0
              (let (p (name-place h k) v (if p (loadv (slot-at h p) 0) (val 0)))
                (if (= v 0) (go h (class-wanted h) (+ i 1))
                  (and absent (or JS (function-object? v)))
                    (cell-learnt t site first (cell-for first k v) as))))))))))
;; What texts have in common, or functions.
(def (met-kind (t val)) (if (str? t) MET-TEXTS (and JS (function-object? t)) MET-FUNCTIONS 0))
(rare (common-learnt met site (k val) (v val))
  (let (h (index-of-meta (loadv ROOTS (if (= met MET-TEXTS) R-STRINGS R-FUNCTION-PROTO))) own (if (and (block-on B-CLASSES) (table? h)) (class-made h 80) NO-CLASS))
    (if (or (= own NO-CLASS) (not (function-object? v)) (not (relied own)) (not (more-learnt? site))) 0
      (let (cell (cell-for own k v)) (if cell (do (store8 site 24 met) (store8 site 32 cell) (counted! site) 1) 0)))))
(closed (cell-learnt (t val) site c cell as) (if cell (do (store8 site 24 (| (layout-word t) as)) (store2 site 18 c) (store8 site 32 cell) (counted! site))))
;; ONE SITE, SEVERAL KINDS. A site that has learnt as often as it may hands on to another one for the same name, in word 48, which learns what this one doesn't
;; know. So each kind of table is looked up once, up to KINDS of them, however they take turns.
(def KINDS 4)
;; The low 48 bits link the next site. The upper bits count turns at the head and mark prior promotion elsewhere.
(def (following-site site) (pointer (& (load8 site 48) LOW-48)))
(def (site-turns site) (load2 site 54))
(closed (site! at (v val))
  (store8 at 0 v) (store8 at 8 NOTHING-MET) (store8 at 16 0) (store8 at 24 NOTHING-MET)
  (store8 at 32 0) (store8 at 40 0) (store8 at 48 0))
(def (next-site site)
  (let (more (following-site site))
    (if more more (let (s (pointer (+ (int (room-for K-BYTES PLAIN (* 8 (+ SITE-WORDS 1)) 0)) 8))) (do (site! s (loadv site 0)) (store8 site 48 (| (load8 site 48) (int s))) s)))))
;; Promote a new kind immediately. For returning kinds cycle through 1..16,
;; keeping zero distinct even after arbitrarily many turns.
(rare (to-front site s)
  (if (!= s site)
    (let (n (if (site-turns s) (+ (& (site-turns site) 15) 1) 0))
      (do (if n (store2 site 54 n)) (if (not (& n 15)) (do (seldom n) (store2 s 54 1) (sites-change site s)))))))
(closed (sites-change a b)
  (counted! a) (counted! b)
  (words-change a b 8) (words-change a b 24) (words-change a b 32)
  (let (place (load4 a 16) type (load1 a 21) empty (load2 a 46))
    (store4 a 16 (load4 b 16)) (store1 a 21 (load1 b 21)) (store2 a 46 (load2 b 46))
    (store4 b 16 place) (store1 b 21 type) (store2 b 46 empty)))
(def (words-change a b at) (let (x (load8 a at)) (do (store8 a at (load8 b at)) (store8 b at x))))
(def (nil-in-slot (t val) site) val (if (empty-behind? t site) (val 0) (nameless t site)))
;; Where kinds take turns the object is asked, not the sites: its name says in which slot it usually stands, and each class has a cell for it. 0: neither says it.
(closed (from-any (o val) (k val)) val
  (let (p (if (str? k) (home-place o k) 0) v (if p (loadv (slot-at o p) 0) (val 0)))
    (if (!= v 0) v (let (cell (cell-known o k)) (if cell (loadv cell 0) (val 0))))))
;; Seldom the first of them knows it, as that was asked before. One look at each: the layout's word says all that is needed.
(rare (index-learnt (t val) site) val
  (if (meets-text? t site) (loadv (load8 site 32) 0)
    ;; Nothing to learn: the length of a text lies in it.
    (and JS (str? t) (= (loadv site 0) (js-length))) (int-word (units t))
    (let (o (owner-of t))
      (if (not (table? o))
        (let (met (do (at-row! (+ site AT-NAME)) (met-kind t)))
          (rec go (s site n KINDS)
            (if (and (load8 s 32) (= (load8 s 24) met)) (loadv (load8 s 32) 0)
              (or (= n 1) (and (= (load8 s 8) NOTHING-MET) (= (load8 s 24) NOTHING-MET))) (index-looked-up t s)
              (go (next-site s) (- n 1)))))
        (let (w (| (layout-word o) (met-as t o)) any (if (site-turns site) (from-any o (loadv site 0)) (val 0)))
          (if (!= any 0) any (rec go (s site n KINDS)
            (let (v (if (= (load8 s 8) (as-met w)) (loadv (site-slot (site-base o w) s) 0) (val 0)))
              (if (!= v 0) (do (if (!= s site) (to-front site s)) v)
                (and (= (load8 s 8) (as-met w)) (= o t)) (do (if (!= s site) (to-front site s)) (nil-in-slot t s))
                (and (= (load8 s 24) w) (= (load2 s 18) (class-in o))) (let (v (loadv (load8 s 32) 0)) (do (if (!= s site) (to-front site s)) v))
                (following-site s) (go (following-site s) (- n 1))
                (= n 1)
                  (let (k (loadv site 0) p (if (and (= o t) (str? k)) (home-place o k) 0)
                        v (if p (loadv (slot-at o p) 0) (val 0)))
                    (if (!= v 0) v (index-learnt-here t s)))
                (and (= (load8 s 8) NOTHING-MET) (= (load8 s 24) NOTHING-MET)) (index-learnt-here t s)
                (index-learnt-here t (next-site s)))))))))))
(def (note-site-fn site (v val)) val
  (do (if (function-object? v)
        (let (old (load2 site 22) fn-id (number-of v))
          (store2 site 22 (if (= old 0) (min fn-id 0xffff) (= old fn-id) old 0xffff))))
      v))
(closed (index-learnt-here (t val) site) val
  (let (o (owner-of t) cell (if (table? o) (do (if (= (class-in o) NO-CLASS) (class-told o)) (cell-known o (loadv site 0))) 0))
    ;; Who finds a cell that is there has it for the next of that kind, however much the site has learnt.
    ;; One whose class wasn't known until now may be what the site remembers: then it has learnt nothing.
    (if (and cell (or (>= (& (load1 site 20) (- UNUSUAL 1)) LEARNS) (and (= cell (load8 site 32)) (matched-base o (met-word (load8 site 24))))))
      (do (if (and JS (not (own? (layout-of o)))) (cell-learnt o site (class-in o) cell (met-as t o))) (note-site-fn site (loadv cell 0))) (index-looked-up t site))))
(closed (index-looked-up (t val) site) val
  (let (k (loadv site 0) v (if (or JS (table? t)) (lua-index t k) (beyond-index t k)) o (owner-of t))
    (do
      (if (not (table? o)) (let (met (met-kind t)) (if (not (and met (str? k) (common-learnt met site k v))) (unusual! site)))
        (and (function-object? v) (str? k) (let (p (name-place o k)) (and p (alike-so-far? site o p)))) 0
        ;; A site that has learnt enough still gives each further class its cell: the next object of that class is answered by it (`cell-known`).
        (str? k)
          (let (more (more-learnt? site) p (name-place o k)) (if p (if more (remember-name site o p (met-as t o))) (and (not (own? (layout-of o))) (= (inside o) INSIDE)) (behind-learnt o site k 1 (met-as t o)))))
      (note-site-fn site v))))
;; What is kept in an object: a number too large for its word becomes an object first, since an object may move and the place where it is kept is a plain address.
;; That is rare. In code made while the program runs whoever leaves here leaves knowing that all others have a word.
(def (at-hand (v val)) val
  (if (= (facts-say F-UNWRITTEN v v) 1) (let (n (int-of v)) (if (small? (int-word n)) v (boxed-int n))) v))
(def (no-newindex? (m val))
  (or JS (= (facts-say F-NO-NEWINDEX (val 0) (val 0)) 1) (= m 0) (= (meta-word m) (load8 INDEX-ONLY 0)) (not (perhaps-in? (meta-layout m) (loadv ROOTS R-NEWINDEX)))))
(def (lua-set-at (t val) site (w val)) val
  (let (v (at-hand w) base (met-base t (load8 site 8)))
    (do (if base
          (let (ty (facts-say F-SLOT-TYPE (val site) v))
            (if (fits? (if (= ty -1) (load1 site 21) ty) v)
              (let (p (site-slot base site))
                (if (or (= (facts-say F-META (val 0) t) 0) (= ty 1) (= ty 2) (= ty 4) (loadv p 0) (no-newindex? (loadv t 24)))
                  (store8 p 0 v)
                  (set-learnt t site v)))
              (set-learnt t site v)))
          (and JS (& (load8 site 8) OF-FUNCTION)) (set-on-function t site v)
          (and (!= (facts-say F-TURN t t) -1) (following-site site)) (set-second t (following-site site) site v)
          (set-learnt t site v))
        v)))
;; Where two kinds take turns, code made while the program runs knows both. S is the next site.
(def (set-second (t val) s site (v val)) val
  (let (base (met-base t (load8 s 8)))
    (if (and base (fits? (load1 s 21) v) (or (loadv (site-slot base s) 0) (no-newindex? (loadv t 24)))) (do (store8 (site-slot base s) 0 v) v) (set-learnt t site v))))
(late (set-on-function (t val) site (v val)) val
  (let (base (matched-base (owner-of t) (met-word (load8 site 8))) ty (facts-say F-SLOT-TYPE (val site) v))
    (if (and base (fits? (if (= ty -1) (load1 site 21) ty) v)) (do (store8 (site-slot base site) 0 v) v) (set-learnt t site v))))
;; The sites behind the first one are asked in turn, as for reading. Each keeps the first kind that it met, the last one the newest.
(rare (set-learnt (t val) site (v val)) val
  (let (o (owner-of t) w (if (table? o) (| (layout-word o) (met-as t o)) 0))
    (rec go (s site n KINDS)
      (let (known (load8 s 8) p (if (= known (as-met w)) (site-slot (site-base o w) s) 0))
        (if (and p (fits? (load1 s 21) v) (or (loadv p 0) (no-newindex? (meta-of o)))) (do (store8 p 0 v) (if (!= s site) (to-front site s)) v)
          (or p (= known NOTHING-MET) (not w) (= n 1)) (set-looked-up t s o v)
          (go (next-site s) (- n 1)))))))
;; The site remembers nothing for the first value of a global: if it writes another one it is seen here again.
(def (first-written? p (old val) (v val)) (if (= old 0) 1 (do (if (!= old v) (varies! p)) 0)))
(closed (set-looked-up (t val) site (o val) (v val)) val
  (let (k (loadv site 0) p (if (str? k) (name-place o k) 0))
    (do (if (and p JS (= o (loadv ROOTS R-GLOBALS)) (first-written? p (loadv (slot-at o p) 0) v)) 0
          (and p (not (and JS (js-fixed-length? t k)))) (remember-name site o p (met-as t o)) (unusual! site)) (if (or JS (table? t)) (lua-set-index t k v) (set-other t k v (+ site AT-NAME))))))
;; A field that always holds one kind of number has a place behind the slots of its table, where the number stands as it is. KNOWN is how
;; far, a multiple of 8 below 0, + 1 for floats. That of a table that is there from the start lies in an object of its own, and KNOWN is its address,
;; since only addresses move on when the finished program is laid out, no distances.
(def (number-place (t val) known) (if (> known 0) (pointer (& known -8)) (not (block-on B-NUMBERS-OUT)) (- (+ (int t) (inside t)) (& known -8)) (pointer (slot-at t (>> (- 0 (& known -8)) 3)))))
(def (as-number? known) (or (and (< known -3) (!= (& known 6) 2)) (> known 0xffffffff)))
;; A fixed small integer needs no slot. Its tagged word fits above three bits, so the
;; result is still negative and below -3. Bit 2 is free in offsets and aligned addresses.
(def (fixed-field v) (| (<< v 3) 4))
(def (fixed-field? known) (& known 4))
(def (is-float known) (& known 1))
(def (number-at (t val) known) val (if (fixed-field? known) (val (>>> known 3)) (let (w (load8 (number-place t known) 0)) (if (is-float known) (num-val (num w)) (int-val w)))))
(def (number-put (t val) known (v val)) (if (not (fixed-field? known)) (store8 (number-place t known) 0 (if (is-float known) (int (num-of v)) (int-of v)))))
;; What stands at place p of t, which is that of name k, with what the facts say of it.
(def (field-at (t val) (k val) p) val (told (under-key (int k)) (loadv (slot-at t p) 0) t))
(def (place-in (t val) (k val) known)
  (if (>= known 0) known (home-place t k)))
;; its metatable, 0 at once if the facts say that it never gets one
(def (no-meta? (t val)) (or (= (facts-say F-META (val -1) t) 0) (bare-table? t)))
(def (meta-in (t val)) val (if (= (facts-say F-META (val -1) t) 0) (val 0) (told (under-key META) (meta-of t) t)))
;; What stands under name k in t itself, with what the facts say of it. (Facts keep the metatable under 3.)
(def (under (t val) (k val)) val
  (let (p (facts-say F-PLACE k t)) (told (under-key (int k)) (if (> p 0) (loadv (slot-at t p) 0) (= p 0) (val 0) (field-get t k)) t)))
;; Facts may say that a list has at least so many elements, from when it is made on.
(def (list-count-known (t val) (list val)) (int (told 12 (val (load4 list 8)) t)))
(def (count-known (t val)) (list-count-known t (list-of t)))
(def (under-key k) (+ (<< k 1) 1))

;; The low word counts list elements, the high word reserves named slots.
;; Allocate the list last so it can grow in place until the next allocation.
(def (lua-table (layout val) (many val)) val
  (finalizers-first)
  (let (layout (if (and JS (= (load1 layout 0) K-VALS)) (loadv layout 8) layout))
    (then-made (if (and JS (= (tag-of many) T-MANY)) (plain-table-with layout (val (address many)))
      (and (= (facts-say F-ROUND (val B-REGION) (val 0)) 1) (& (int many) IN-REGION)) (table-in-region layout (^ (int many) IN-REGION))
      ;; the usual one: all is known of it but the layout. An object of JS whose names are known gets no room for more.
      (or (= (int many) 0) (and JS (!= (keys-count layout) 0) (= (& (int many) 0xffffffff) 0))) (table-with layout)
      (table-with-both HEAP layout (int many))))))
(def (table-with-both at (layout val) many) val
  (let (n (& many 0xffffffff) layout (told F-SETTLED layout layout) t (table-expecting at layout (if (and JS (!= (keys-count layout) 0)) 0 (>> many 32))))
    (if (and n (not (room-behind layout))) (store8 t 16 (new-list-at at n))) t))
(ahead (table-in-region (layout val) many) val (table-with-both REGION layout many))
(closed (set-other (t val) (k val) (w val) row)
  (from-row! row)
  (if (no-base? t) (no-field t k 1) (set-further t k (at-hand w))))
(def (special-list-set (t val) (k val) (w val) (list val) known)
  (if (and (bool-list? t known) (u< (list-index k) (list-count-known t list)))
    (bool-list-set t k w)
    (and (base-0-list? t known) (u< (int-of k) (list-count-known t list)))
    (at-set list (+ (int-of k) 1) w)
    (set-in t k w list (list-count-known t list) (= (facts-say F-META (val -1) t) 0))))
(def (in-its-form (t val) (k val) (w val)) val (if (and JS (= (facts-say F-ONE-FORM k t) 1) (!= w 0)) (num-val (as-fraction w)) w))
(def (lua-set-index (t val) (k val) (v val)) val
  (let (known (facts-say F-PLACE k t) w (in-its-form t k v))
    (do (if (not (table? t)) (set-other t k w (this-row))
          (and (u< (+ known 6) 6) (int? k))
            (let (list (if JS (list-for t) (list-of t)) view (if JS (view-known list) 0))
              (if (and JS (> view 0)) (if (and (view-is? list (list-index k) view) (view-takes? view w)) (view-put-in list (list-index k) view w) (view-set-missed t k (at-hand w)))
                (and JS view (typed? list)) (typed-set list (list-index k) w)
                (< known -1) (special-list-set t k (at-hand w) list known)
                (set-in t k (at-hand w) list (list-count-known t list) (or (= (facts-say F-META (val -1) t) 0) (= (facts-say F-NO-NEWINDEX (val 0) (val 0)) 1)))))
          (set-index-named t k w known))
        v)))
;; The same for a table that is just being made: nothing stands there, and it has no metatable yet.
(def (lua-field (t val) (k val) (u val)) val
  (let (known (facts-say F-PLACE k t) packed (as-number? known) w (in-its-form t k u)
        v (if packed w (at-hand w)) p (place-in t k known))
    (do (if packed (number-put t known v)
          (and (int? k) (bool-list? t known)) (bool-list-set t k v)
          (and (int? k) (base-0-list? t known)) (at-set (list-of t) (+ (int-of k) 1) v)
          p (put-slot t p v)
          (or (!= v 0) (and JS (not (int? k))) (!= (load8 (layout-of t) 72) -1)) (raw-set t k v))
      v)))
(def (lua-cell (w val)) val (let (v (at-hand w) c (allocate K-VALS 1 16 16)) (do (store8 c 8 v) c)))
;; The upper half of a closure's function word carries its call kind.
;; The capture count brings it along without an extra construction row.
(def JS-NONCONSTRUCTOR (<< 1 32)) (def JS-CLASS (<< 2 32))
(def JS-ARITY 34)   ; formal length plus one, zero on library and internal functions: 6 bits
(def IS-ASYNC 1) (def IS-MANY 2)
(def JS-KIND 40)   ; whether it goes on later: IS-ASYNC, IS-MANY (js/forms.qc)
(def (js-flags x) (& x (<< -1 32)))
(def (lua-closure f captures) val
  (let (ups (if JS (& captures 0xffffffff) captures) listed (& (fn-notes (fn f)) LISTED) kind (if listed K-LISTED K-FN) bytes (up-word ups)
        c (do (finalizers-first) (allocate-as kind (header kind 2 bytes) bytes bytes)))
    (do (store8 c 8 (if JS (| f (js-flags captures)) f)) (if JS (store8 c 16 0)) c)))
(def (make-closure f listed ups) val
  (let (c (allocate (if listed K-LISTED K-FN) 2 (+ 16 (<< ups 3)) 16)) (do (store8 c 8 f) c)))
;; lists: none or several values as one word
(def (lua-nothing) val (loadv ROOTS R-NOTHING))
(def (lua-first (x val)) val (if (list? x) (if (list-count x) (list-at x 0) (val 0)) x))
(def (lua-pick (x val) i) val (if (list? x) (if (u< i (list-count x)) (list-at x i) (val 0)) (= i 0) x (val 0)))
(def (lua-rest (l val) n) val (if (= n 0) l (let (m (- (list-count l) n)) (part-to (list-room (if (< m 0) 0 m)) l n))))
(def (lua-list n (x val)) val (list-room (+ n (count-in x))))   ; room for n values and those in x
(def (lua-list-put (l val) (v val)) val (list-add l v))
(def (lua-list-join (l val) (x val)) val (part-to l x 0))
;; a variable <close> is declared; the last n of them are closed
(closed (lua-open-var (v val) (name val)) val
  (do (if (lua-truth v) (if (= (meta-method v "__close") 0) (says "variable '" name "' got a non-closable value")))
    (let (o (allocate K-VALS 2 32 32))
      (do (store8 o 8 (+ (open-depth) 1)) (store8 o 16 v) (store8 o 24 (loadv ROOTS R-OPEN)) (store8 ROOTS R-OPEN o) (val 0)))))
(closed (lua-close-vars (n val)) val (rec go (n (int n)) (if (= n 0) (val 0) (do (closed-one (val 0)) (go (- n 1))))))
;; Each argument by itself: so does a function that takes a list where the facts know the version of it for this many. This only asks: the call is still to come.
(def (takes-words? (f val)) (or (= (kind-of f) K-FN) (!= (facts-say F-VERSION (val 1) (val 0)) -1)))
;; calls with 0 and 1 arguments: only the first result, and behind it all of them. Those with more go on in the same order in rules.qc.
;; What a function gives where one value is asked for. In JavaScript it never gives more or less.
(def (one-given (x val)) val (if JS x (lua-first x)))
(kin (lua-one-0 (f val)) val (if (takes-words? f) (one-given (enters f 0 0 0 0 0 0)) (one-other-0 f)))
(kin (lua-call-0 (f val)) val (if (takes-words? f) (enters f 0 0 0 0 0 0) (= f 0) (no-function f) (listed-0 f)))
;; Where the length of what a push gets stands. Nobody else may ask: no fact was kept for him.
(def (length-at (a val)) (facts-say F-PLACE (loadv ROOTS R-LEN) a))
(def (pops? (f val) (a val)) (and JS (= (facts-say F-CALLEE f (val js-pop)) 1) (table? a) (> (length-at a) 0)))
(kin (lua-one-1 (f val) (a val)) val
  (let (k (kind-of f)) (if (and JS (pops? f a)) (pop-at a (length-at a)) (takes-words? f) (one-given (enters f a 0 0 0 0 0)) (and (not JS) (= k K-LISTED) (= (number-of f) lib-assert)) (if (lua-truth a) a (fails "assertion failed!")) (one-other-1 f a))))
(kin (lua-call-1 (f val) (a val)) val (if (and JS (pops? f a)) (pop-at a (length-at a)) (takes-words? f) (enters f a 0 0 0 0 0) (= f 0) (no-function f) (listed-1 f a)))
(use "lua/rules.qc")

;; ROUNDS (lua/rounds.qc). Round n begins: where its objects will lie, nil if nothing is known of it.
(def (round-free? (n val)) (and (not (& (int n) REGIONAL)) (= (facts-say F-ROUND n (val (load8 HELD-FROM 0))) 1)))   ; both answers are possible until all is proven
(def (lua-mark (n val)) val (if (& (int n) REGIONAL) (int-val (int (load8 REGION 32))) (round-free? n) (int-val (int (load8 HEAP 0))) (val 0)))
;; The floor for the rounds around it. Nobody has got hold of anything new yet.
(def (lua-floor (n val)) val
  (if (& (int n) REGIONAL) (let (w (load8 REGION 16)) (do (store8 REGION 16 (- (load8 REGION 0) (load8 REGION 24))) (int-val w)))
    (round-free? n) (let (w (load8 HELD-FROM 0)) (do (store8 HELD-FROM 0 NOTHING-HELD) (int-val w))) (val 0)))
(def (lua-floor-back (w val) (n val)) val
  (do (if (& (int n) REGIONAL) (do (store8 REGION 0 (min (load8 REGION 0) (+ (load8 REGION 24) (load8 REGION 16)))) (if (and (block-on B-AFAR) (load8 AFAR 24)) (afar-rounded)) (store8 REGION 16 (int-of w)))
        (= w (val 0)) 0 (store8 HELD-FROM 0 (min (load8 HELD-FROM 0) (int-of w)))) w))
(def (lua-free (m val) (n val)) val (do (if (& (int n) REGIONAL) (if (!= (int-of m) (load8 REGION 32)) (region-grows (int-of m))) (= m (val 0)) 0 (if (<= (int-of m) (load8 HELD-FROM 0)) (store8 HEAP 0 (pointer (int-of m))))) m))
