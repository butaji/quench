;; LUA'S OPERATIONS: what each one means. This and the library are the only places that know it.
(use "core/run.qc")
(use "rt/table.qc")
(use "lua/number.qc")

;; words the runtime needs, among the roots
(def R-NOTHING 40)
(def R-GLOBALS 48)
(def R-STRINGS 56)       ; the metatable of all-results strings
(def R-INDEX 64)
(def R-NEWINDEX 72)
(def R-NEXT 80)
(def R-LOADED 88)

(def (small? (v val)) (= (tag-of v) T-INT))
(def (number? (v val)) (or (>= (tag-of v) T-INT) (float? v) (= (kind-of v) K-INT)))
(def (two-small? (a val) (b val)) (u<= (<< T-INT TAG) (& (int a) (int b))))
(def (u<= a b) (= (u< b a) 0))
(def (to-num (v val)) num (if (float? v) (num-of v) (float (int-of v))))

(def (fail (what val)) val (val (throw (list-2 (val FALSE) what))))
(def (says text (a val) more) val (fail (str-join (str-text text) (str-join a (str-text more)))))
(def (type-text (v val)) (if (= v 0) "nil" (= (tag-of v) T-BOOL) "boolean" (number? v) "number" (case (kind-of v) K-STR "string" K-TABLE "table" "function")))
(def (type-name (v val)) val (str-text (type-text v)))

;; LISTS: none or several values as one word, an object with the tag T-MANY: header, count, values
(def K-LIST 17)
(def (list? (v val)) (= (tag-of v) T-MANY))
(def (list-room n) val (let (l (object K-LIST 2 (+ 16 (<< n 3)))) (val (| (int l) (<< T-MANY TAG)))))
(def (list-count (l val)) (load8 (address l) 8))
(def (list-at (l val) i) val (loadv (+ (address l) (<< i 3)) 16))
(def (list-add (l val) (v val)) val (let (p (address l) n (load8 p 8)) (do (store8 (+ p (<< n 3)) 16 v) (store8 p 8 (+ n 1)) l)))
(def (lua-list n) val (list-room n))
(def (lua-list-put (l val) (v val)) val (list-add l v))
(def (count-in (x val)) (if (list? x) (list-count x) 1))
(def (lua-pick (x val) i) val (if (list? x) (if (u< i (list-count x)) (list-at x i) (val 0)) (= i 0) x (val 0)))
(def (lua-first (x val)) val (if (list? x) (if (list-count x) (list-at x 0) (val 0)) x))
(def (part-to (r val) (x val) from) val
  (let (n (count-in x)) (rec go (i from) (if (< i n) (do (list-add r (lua-pick x i)) (go (+ i 1))) r))))
(def (lua-list-join (l val) (x val)) val (let (r (list-room (+ (list-count l) (count-in x)))) (do (part-to r l 0) (part-to r x 0))))
(def (lua-rest (l val) n) val (let (m (- (list-count l) n)) (part-to (list-room (if (< m 0) 0 m)) l n)))
(def (lua-nothing) val (loadv ROOTS R-NOTHING))
(def (list-1 (a val)) val (list-add (list-room 1) a))
(def (list-2 (a val) (b val)) val (list-add (list-add (list-room 2) a) b))
(def (list-3 (a val) (b val) (c val)) val (list-add (list-add (list-add (list-room 3) a) b) c))

;; FUNCTIONS: header, number in the program's table + identity * 2^32, upvalues. K-LISTED ones take their arguments as one list.
(def K-LISTED 19)
(def (number-of (f val)) (load4 f 8))
(def (lua-function? (v val)) (let (k (kind-of v)) (or (= k K-FN) (= k K-LISTED))))
(def (lua-closure f ups) val
  (let (c (object (if (& (fn-notes (fn f)) LISTED) K-LISTED K-FN) 2 (+ 16 (<< ups 3)))) (do (store8 c 8 f) c)))
(def (lua-cell (v val)) val (let (c (vals-block 1)) (do (store8 c 8 v) c)))
;; the door from machine code into the interpreter: the code of each Lua function that has none of its own yet
(def (lua-enter (f val) (a val) (b val) (c val) (d val) (e val) (g val) (h val)) val
  (let (r (fn (number-of f)) n (fn-registers r) at (frame (if (< n 8) 8 n)))
    (do (store8 at 0 f) (store8 at 8 a) (store8 at 16 b) (store8 at 24 c) (store8 at 32 d) (store8 at 40 e) (store8 at 48 g)
      (interpret r at))))

(def (list-args (f val) (l val)) val
  (case (kind-of f)
    K-LISTED (val (call (number-of f) f l))
    K-FN (let (n (list-count l)) (val (call (number-of f) f (lua-pick l 0) (lua-pick l 1) (lua-pick l 2) (lua-pick l 3) (lua-pick l 4) (lua-pick l 5))))
    (let (m (meta-method f "__call"))
      (if (= m 0) (says "attempt to call a " (type-name f) " value")
        (list-args m (lua-list-join (list-1 f) l))))))
(def (lua-call-0 (f val)) val (if (= (kind-of f) K-FN) (val (call (number-of f) f)) (list-args f (lua-nothing))))
(def (lua-call-1 (f val) (a val)) val (if (= (kind-of f) K-FN) (val (call (number-of f) f a)) (list-args f (list-1 a))))
(def (lua-call-2 (f val) (a val) (b val)) val (if (= (kind-of f) K-FN) (val (call (number-of f) f a b)) (list-args f (list-2 a b))))
(def (lua-call-3 (f val) (a val) (b val) (c val)) val
  (if (= (kind-of f) K-FN) (val (call (number-of f) f a b c)) (list-args f (list-3 a b c))))
(def (lua-call-4 (f val) (a val) (b val) (c val) (d val)) val
  (if (= (kind-of f) K-FN) (val (call (number-of f) f a b c d)) (list-args f (lua-list-join (list-3 a b c) d))))
(def (lua-call-5 (f val) (a val) (b val) (c val) (d val) (e val)) val
  (if (= (kind-of f) K-FN) (val (call (number-of f) f a b c d e)) (list-args f (lua-list-join (list-3 a b c) (list-2 d e)))))
(def (lua-call-6 (f val) (a val) (b val) (c val) (d val) (e val) (g val)) val
  (if (= (kind-of f) K-FN) (val (call (number-of f) f a b c d e g)) (list-args f (lua-list-join (list-3 a b c) (list-3 d e g)))))
(def (lua-call-list (f val) (l val)) val (list-args f l))
(def (lua-one-0 (f val)) val (lua-first (lua-call-0 f)))
(def (lua-one-1 (f val) (a val)) val (lua-first (lua-call-1 f a)))
(def (lua-one-2 (f val) (a val) (b val)) val (lua-first (lua-call-2 f a b)))
(def (lua-one-3 (f val) (a val) (b val) (c val)) val (lua-first (lua-call-3 f a b c)))
(def (lua-one-4 (f val) (a val) (b val) (c val) (d val)) val (lua-first (lua-call-4 f a b c d)))
(def (lua-one-5 (f val) (a val) (b val) (c val) (d val) (e val)) val (lua-first (lua-call-5 f a b c d e)))
(def (lua-one-6 (f val) (a val) (b val) (c val) (d val) (e val) (g val)) val (lua-first (lua-call-6 f a b c d e g)))
(def (lua-one-list (f val) (l val)) val (lua-first (list-args f l)))
(def CALL-LIST 7)
(def ONE-RESULT 8)

;; TRUTH
(def (lua-truth (v val)) (and (!= v 0) (!= v FALSE)))
(def (lua-bool t) val (val (if t TRUE FALSE)))
(def (lua-flip t) (= t 0))
(def (lua-some (v val)) (!= v 0))

;; METATABLES
(def (meta (v val)) val (if (= (kind-of v) K-TABLE) (meta-of v) (= (kind-of v) K-STR) (loadv ROOTS R-STRINGS) (val 0)))
(def (name-of t) val (named (str-text t)))
(def R-NAMES 16)
(def (named (x val)) val
  (let (known (raw-get (loadv ROOTS R-NAMES) x)) (if (!= known 0) known (let (x (lasting x)) (do (raw-set (loadv ROOTS R-NAMES) x x) x)))))
(def (meta-method (v val) t) val (let (m (meta v)) (if (= m 0) m (raw-get m (name-of t)))))
(def (either-method (a val) (b val) t) val (let (m (meta-method a t)) (if (= m 0) (meta-method b t) m)))

;; ARITHMETIC. Small whole numbers and floats go first, all else through `arith`.
(def (lua-add (a val) (b val)) val
  (if (two-small? a b) (int-val (+ (int48 a) (int48 b))) (and (float? a) (float? b)) (num-val (f+ (num-of a) (num-of b))) (arith 0 a b)))
(def (lua-sub (a val) (b val)) val
  (if (two-small? a b) (int-val (- (int48 a) (int48 b))) (and (float? a) (float? b)) (num-val (f- (num-of a) (num-of b))) (arith 1 a b)))
(def (lua-mul (a val) (b val)) val
  (if (and (float? a) (float? b)) (num-val (f* (num-of a) (num-of b))) (arith 2 a b)))
(def (lua-mod (a val) (b val)) val
  (if (and (two-small? a b) (> (int48 b) 0)) (int-val (mod-of (int48 a) (int48 b))) (arith 3 a b)))
(def (lua-idiv (a val) (b val)) val (arith 4 a b))
(def (lua-div (a val) (b val)) val
  (if (and (float? a) (float? b)) (num-val (f/ (num-of a) (num-of b))) (arith 5 a b)))
(def (lua-pow (a val) (b val)) val (arith 6 a b))
(def (lua-band (a val) (b val)) val (if (two-small? a b) (int-val (& (int48 a) (int48 b))) (arith 7 a b)))
(def (lua-bor (a val) (b val)) val (arith 8 a b))
(def (lua-bxor (a val) (b val)) val (if (two-small? a b) (int-val (^ (int48 a) (int48 b))) (arith 9 a b)))
(def (lua-shl (a val) (b val)) val (arith 10 a b))
(def (lua-shr (a val) (b val)) val (arith 11 a b))
(def (lua-unm (a val)) val
  (if (whole? a) (int-val (- 0 (int-of a))) (float? a) (num-val (num (^ (int (num-of a)) (<< 1 63)))) (arith 12 a a)))
(def (lua-bnot (a val)) val (arith 13 a a))
(def (op-name k)
  (case k 0 "__add" 1 "__sub" 2 "__mul" 3 "__mod" 4 "__idiv" 5 "__div" 6 "__pow" 7 "__band" 8 "__bor" 9 "__bxor" 10 "__shl" 11 "__shr" 12 "__unm" "__bnot"))
(def (mod-of a b) (let (r (% a b)) (if (and (!= r 0) (< (^ r b) 0)) (+ r b) r)))
(def (idiv-of a b) (let (q (/ a b)) (if (and (!= (* q b) a) (< (^ a b) 0)) (- q 1) q)))
(def (shifted a n) (if (<= n -64) 0 (< n 0) (>> a (- 0 n)) (< n 64) (<< a n) 0))
(def (arith k (a val) (b val)) val
  (let (x (as-number a) y (as-number b) bits (or (u< (- k 7) 5) (= k 13)))
    (if (or (= x 0) (= y 0) (and bits (or (str? a) (str? b)) (!= (either-method a b (op-name k)) 0))) (arith-meta k a b x bits)
      bits (int-val (bits-op k (as-int x k) (as-int y k)))
      (and (whole? x) (whole? y) (!= k 5) (!= k 6)) (int-val (int-op k (int-of x) (int-of y)))
      (num-val (num-op k (to-num x) (to-num y))))))
(def (bits-op k a b) (case k 7 (& a b) 8 (| a b) 9 (^ a b) 10 (shifted a b) 11 (shifted a (- 0 b)) (^ a -1)))
(def (int-op k a b)
  (case k 0 (+ a b) 1 (- a b) 2 (* a b) 12 (- 0 a)
    (if (= b 0) (int (fail (str-text (if (= k 3) "attempt to perform 'n%%0'" "attempt to perform 'n//0'"))))
      (= b -1) (if (= k 3) 0 (- 0 a))
      (= k 3) (mod-of a b)
      (idiv-of a b))))
(def (num-op k (a num) (b num)) num
  (case k 0 (f+ a b) 1 (f- a b) 2 (f* a b) 3 (float-mod a b) 4 (floor (f/ a b)) 5 (f/ a b) 6 (power-of a b) (f- 0.0 a)))
(def (float-mod (a num) (b num)) num
  (if (or (not (f= a a)) (not (f= b b)) (f= b 0.0) (odd-num a)) (num 0x7ff8000000000000)
    (odd-num b) (if (or (f= a 0.0) (= (f< a 0.0) (f< b 0.0))) a b)
    (let (r (float-rest a b)) (if (and (not (f= r 0.0)) (!= (f< r 0.0) (f< b 0.0))) (f+ r b) r))))
;; exact, as C's fmod: takes off the largest b * 2^n that fits, again and again
(def (float-rest (a num) (b num)) num
  (let (minus (f< a 0.0) x (magnitude a) y (magnitude b)
        r (rec go (x x)
            (if (f< x y) x
              (go (f- x (rec big (n (- (& (>> (int x) 52) 2047) (& (>> (int y) 52) 2047))) (let (z (f* y (two-to n))) (if (f<= z x) z (big (- n 1))))))))))
    (if (or minus (and (f= r 0.0) (< (int a) 0))) (num (^ (int r) (<< 1 63))) r)))
(def (two-to n) num (if (> n 1023) (f* (two-to 1023) (two-to (- n 1023))) (< n -1022) (f* (two-to -1022) (two-to (+ n 1022))) (num (<< (+ n 1023) 52))))
(def (magnitude (x num)) num (num (& (int x) (- (<< 1 63) 1))))
(def (power-of (a num) (b num)) num
  (let (n (trunc b))
    (if (and (f= (float n) b) (u< (+ n 1024) 2049))
        (let (x (rec go (n (if (< n 0) (- 0 n) n) x a r 1.0) (if (= n 0) r (go (>> n 1) (f* x x) (if (& n 1) (f* r x) r))))) (if (< n 0) (f/ 1.0 x) x))
      (f= b 0.5) (fsqrt a)
      (f= a 1.0) a
      (f<= a 0.0) (if (f= a 0.0) (if (f< b 0.0) (num 0x7ff0000000000000) 0.0) (num 0x7ff8000000000000))
      (exp-of (f* b (log-of a))))))
;; ln x = e ln 2 + 2 atanh((m-1)/(m+1)), m in 0.7 .. 1.4
(def (log-of (x num)) num
  (if (odd-num x) x
    (let (e (- (& (>> (int x) 52) 2047) 1023) m (num (| (& (int x) (- (<< 1 52) 1)) (<< 1023 52))) high (f< (num 0x3ff6a09e667f3bcd) m)
          m (if high (f* m 0.5) m) e (+ e high) z (f/ (f- m 1.0) (f+ m 1.0)) w (f* z z)
          s (rec go (k 23 s 0.0) (if (< k 1) s (go (- k 2) (f+ (f* s w) (f/ 1.0 (float k)))))))
      (f+ (f* (float e) (num 0x3fe62e42fefa39ef)) (f* 2.0 (f* z s))))))
(def (exp-of (x num)) num
  (if (f< 709.8 x) (num 0x7ff0000000000000) (f< x -745.2) 0.0
    (let (n (trunc (floor (f+ (f* x (num 0x3ff71547652b82fe)) 0.5))) r (f- (f- x (f* (float n) (num 0x3fe62e42fee00000))) (f* (float n) (num 0x3dea39ef35793c73)))
          s (rec go (k 14 s 1.0) (if (= k 0) s (go (- k 1) (f+ 1.0 (f/ (f* s r) (float k)))))))
      (f* s (two-to n)))))

;; a number, or a string that reads like one; else nil
(def (as-number (v val)) val (if (number? v) v (str? v) (text-number v) (val 0)))
(def (text-number (s val)) val
  (let (n (str-len s) b (map-room (+ n 8)) from (rec go (i 0) (if (and (< i n) (white (str-byte s i))) (go (+ i 1)) i))
        to (rec go (i n) (if (and (> i from) (white (str-byte s (- i 1)))) (go (- i 1)) i)))
    (do (copy-bytes (+ (int s) BYTES from) b (- to from))
      (let (r (if (= to from) (val 0) (number-in b (+ b (- to from))))) (do (sys 11 b (+ n 8)) r)))))
(def (white c) (or (= c 32) (u< (- c 9) 5)))
;; the whole number that a float is, or the number itself, or nil
(def (whole-of (v val)) val
  (if (whole? v) v
    (float? v) (let (x (num-of v)) (if (and (f<= (num 0xc3e0000000000000) x) (f< x (num 0x43e0000000000000)) (f= (floor x) x)) (int-val (trunc x)) (val 0)))
    (val 0)))
(def (as-int (v val) k) (let (w (whole-of v)) (if (= w 0) (int (fail (str-text "number has no integer representation"))) (int-of w))))
(def (arith-meta k (a val) (b val) (x val) bits) val
  (let (m (either-method a b (op-name k)))
    (if (!= m 0) (lua-first (lua-call-2 m a b))
      (let (bad (if (or (= x 0) (and bits (not (number? a)))) a b))
        (says (if (and bits (number? bad)) "number has no integer representation" bits "attempt to perform bitwise operation on a " "attempt to perform arithmetic on a ") (type-name bad) " value")))))

;; COMPARING
(def NAN-WORD (+ 0x7ff8000000000000 ONE-TAG))
(def (lua-eq (a val) (b val))
  (if (= a b) (!= a NAN-WORD)
    (raw-equal a b) 1
    (and (table? a) (table? b)) (let (m (either-method a b "__eq")) (if (= m 0) 0 (lua-truth (lua-first (lua-call-2 m a b)))))
    0))
(def (raw-equal (a val) (b val))
  (if (= a b) (!= a NAN-WORD)
    (str? a) (and (str? b) (str-same a b))
    (and (number? a) (number? b))
      (if (and (whole? a) (whole? b)) (= (int-of a) (int-of b))
        (and (float? a) (float? b)) (f= (num-of a) (num-of b))
        (whole? a) (let (w (whole-of b)) (and (!= w 0) (= (int-of w) (int-of a))))
        (raw-equal b a))
    0))
(def (lua-lt (a val) (b val)) (if (two-small? a b) (< (int48 a) (int48 b)) (less a b "__lt")))
(def (lua-le (a val) (b val)) (if (two-small? a b) (<= (int48 a) (int48 b)) (less a b "__le")))
(def (less (a val) (b val) name)
  (let (or-same (= (load1 name 11) 'e'))
    (if (and (float? a) (float? b)) (if or-same (f<= (num-of a) (num-of b)) (f< (num-of a) (num-of b)))
      (and (number? a) (number? b))
        (if (float? b) (int-num (int-of a) (num-of b) or-same) (float? a) (num-int (num-of a) (int-of b) or-same)
          or-same (<= (int-of a) (int-of b)) (< (int-of a) (int-of b)))
      (and (str? a) (str? b)) (if or-same (not (str-less b a)) (str-less a b))
      (let (m (either-method a b name))
        (if (!= m 0) (lua-truth (lua-first (lua-call-2 m a b)))
          (let (s (type-name a) t (type-name b))
            (int (if (str-same s t) (says "attempt to compare two " s " values")
              (says "attempt to compare " (str-join s (str-join (str-text " with ") t)) "")))))))))
;; i < x, i <= x
(def (int-num i (x num) or-same)
  (if (not (f= x x)) 0 (f<= (num 0x43e0000000000000) x) 1 (f< x (num 0xc3e0000000000000)) 0
    or-same (<= i (trunc (floor x)))
    (< i (let (y (floor x)) (+ (trunc y) (not (f= y x)))))))
(def (num-int (x num) i or-same)
  (if (not (f= x x)) 0 (f<= (num 0x43e0000000000000) x) 0 (f< x (num 0xc3e0000000000000)) 1
    or-same (<= (let (y (floor x)) (+ (trunc y) (not (f= y x)))) i)
    (< (trunc (floor x)) i)))

;; TABLES
(def (key-of (k val)) val (if (float? k) (let (w (whole-of k)) (if (= w 0) k w)) k))
(def (lua-table) val (new-table))
(def (lua-index (t val) (k val)) val
  (if (= (kind-of t) K-TABLE)
    (let (v (raw-get t (key-of k)))
      (if (!= v 0) v (= (meta-of t) 0) v (index-further t k)))
    (index-further t k)))
(def (index-further (t val) (k val)) val
  (let (m (meta t) h (if (= m 0) m (field-get m (loadv ROOTS R-INDEX))))
    (if (!= h 0) (if (= (kind-of h) K-TABLE) (lua-index h k) (lua-function? h) (lua-first (lua-call-2 h t k)) (lua-index h k))
      (table? t) (val 0)
      (says "attempt to index a " (type-name t) (if (str? k) " value" " value")))))
(def (lua-set-index (t val) (k val) (v val)) val
  (if (= (kind-of t) K-TABLE)
      (let (k (key-of k))
        (if (or (= (meta-of t) 0) (!= (raw-get t k) 0) (= (field-get (meta-of t) (loadv ROOTS R-NEWINDEX)) 0))
            (if (or (= k 0) (= k NAN-WORD)) (says "table index is " (str-text (if (= k 0) "nil" "NaN")) "") (do (raw-set t k v) (val 0)))
          (set-further t k v)))
    (set-further t k v)))
(def (set-further (t val) (k val) (v val)) val
  (let (m (meta t) h (if (= m 0) m (field-get m (loadv ROOTS R-NEWINDEX))))
    (if (= h 0) (says "attempt to index a " (type-name t) " value")
      (lua-function? h) (lua-call-3 h t k v)
      (lua-set-index h k v))))
(def (lua-append (t val) (k val) (l val)) val
  (let (n (count-in l) from (int48 k)) (rec go (i 0) (if (< i n) (do (raw-set t (int-word (+ from i)) (lua-pick l i)) (go (+ i 1))) (val 0)))))
(def (lua-len (v val)) val
  (if (str? v) (int-val (str-len v))
    (let (m (meta-method v "__len"))
      (if (!= m 0) (lua-first (lua-call-1 m v)) (table? v) (int-val (count-of v)) (says "attempt to get length of a " (type-name v) " value")))))

;; TEXT
(def (text-of (v val)) val (if (str? v) v (whole? v) (int-text (int-of v)) (float? v) (num-text (num-of v)) (val 0)))
(def (lua-concat (a val) (b val)) val
  (let (x (text-of a) y (text-of b))
    (if (and (!= x 0) (!= y 0)) (str-join x y)
      (let (m (either-method a b "__concat"))
        (if (!= m 0) (lua-first (lua-call-2 m a b)) (says "attempt to concatenate a " (type-name (if (= x 0) a b)) " value"))))))

;; COUNTING LOOPS. The first value of i, or nil if there is no round; the last one; the one behind i, or nil behind the last.
(def (loop-ints? (a val) (c val)) (and (whole? a) (whole? c)))
(def (loop-number (v val) what) val
  (let (n (if (str? v) (val 0) (as-number v))) (if (= n 0) (says "'for' " (str-text what) " must be a number") n)))
(def (lua-for-first (a val) (b val) (c val)) val
  (let (a (loop-number a "initial value") b (loop-number b "limit") c (loop-number c "step"))
    (if (loop-ints? a c)
      (let (step- (int-of c) i (int-of a))
        (if (= step- 0) (fail (str-text "'for' step is zero"))
          (and (float? b) (not (f= (num-of b) (num-of b)))) (val 0)
          (if (> step- 0) (<= i (limit-of b 1)) (>= i (limit-of b 0))) a (val 0)))
      (let (x (to-num a) z (to-num c) y (to-num b))
        (if (f= z 0.0) (fail (str-text "'for' step is zero"))
          (if (f< 0.0 z) (f<= x y) (f<= y x)) (num-val x) (val 0))))))
(def (limit-of (b val) up)
  (if (whole? b) (int-of b)
    (let (x (num-of b)) (if (f<= (num 0x43e0000000000000) x) (- (<< 1 63) 1) (f< x (num 0xc3e0000000000000)) (<< 1 63) up (trunc (floor x)) (- 0 (trunc (floor (f- 0.0 x))))))))
(def (lua-for-last (a val) (b val) (c val)) val
  (if (not (loop-ints? a c)) (num-val (to-num b))
    (and (float? b) (not (f= (num-of b) (num-of b)))) b
    (let (i (int-of a) step- (int-of c) end (limit-of b (> step- 0)))
      (int-val (if (> step- 0) (+ i (* step- (unsigned-over (- end i) step-))) (- i (* (- 0 step-) (unsigned-over (- i end) (- 0 step-)))))))))
(def (unsigned-over n d) (if (>= n 0) (if (< d 0) 0 (/ n d)) (< d 0) (= (u< n d) 0) (let (q (<< (/ (>> n 1) d) 1)) (+ q (= (u< (- n (* q d)) d) 0)))))
(def (lua-for-up (i val) (last val)) val (if (= i last) (val 0) (small? i) (int-val (+ (int48 i) 1)) (lua-for-next i last (int-word 1))))
(def (lua-for-next (i val) (last val) (c val)) val
  (if (whole? i) (if (= (int-of i) (int-of last)) (val 0) (int-val (+ (int-of i) (int-of c))))
    (let (z (to-num c) x (f+ (num-of i) z) y (num-of last)) (if (if (f< 0.0 z) (f<= x y) (f<= y x)) (num-val x) (val 0)))))

;; one round of a loop over f, s, c
(def (lua-each (f val) (s val) (c val)) val
  (if (and (= f (loadv ROOTS R-NEXT)) (table? s)) (next-pair s c) (lua-call-2 f s c)))
(def (next-pair (t val) (k val)) val
  (let (i (place-after t (key-of k)))
    (if (< i 0) (fail (str-text "invalid key to 'next'"))
      (let (p (next-place t i)) (if (< p 0) (val 0) (list-2 (place-key t p) (place-value t p)))))))
