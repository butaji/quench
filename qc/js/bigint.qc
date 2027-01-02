;; WHOLE NUMBERS OF ANY SIZE (BigInt). One is an object of its own kind: how many digits of 32 bits it has 8, lowest first from 16 on, as all big numbers lie that are read and
;; written (lua/number.qc), and whether it is below 0 in the highest two bytes of its header. Nought has no digits. An operation makes a new one, so none ever changes.
;; A program without them pays nothing: `bigs?` is asked behind all usual ways, and code made for a program that names none knows the answer.
(def (big-in (b val)) (pointer (+ (int b) 8)))
(def (big-count (b val)) (load8 b 8))
(def (big-minus (b val)) (load2 b 6))
(def (big-at (b val) i) (if (< i (big-count b)) (big-word (big-in b) i) 0))
(def MOST-DIGITS (<< 1 25))
(rare (range-fails text) val (thrown (range-error text)))
(closed (big-room n) val
  (let (n (if (u< n MOST-DIGITS) n (do (range-fails "Maximum BigInt size exceeded") 0)) bytes (+ 16 (align8 (<< (max n 1) 2))) b (allocate-wide K-BIG HEAP PLAIN bytes 8)) (do (store8 b 8 n) b)))
(def (big-done (b val) minus) val (do (big-trim (big-in b)) (store2 b 6 (and minus (> (big-count b) 0))) b))
(closed (big-of n) val (let (b (big-room 2)) (do (big-start (big-in b) (if (< n 0) (- 0 n) n)) (big-done b (< n 0)))))
(closed (big-of-word w) val (let (b (big-room 2)) (do (big-start (big-in b) w) (big-done b 0))))   ; W has no sign
(closed (big-low (b val)) (let (w (| (big-at b 0) (<< (big-at b 1) 32))) (if (big-minus b) (- 0 w) w)))   ; its lowest 64 bits
;; Of numbers without their signs: the sum, the larger less the other, and which is larger.
(closed (big-sum (a val) (b val)) val
  (let (n (+ (max (big-count a) (big-count b)) 1) r (big-room n) to (big-in r))
    (rec go (i 0 c 0) (if (< i n) (let (x (+ (big-at a i) (big-at b i) c)) (do (big-set to i x) (go (+ i 1) (>> x 32)))) r))))
(closed (big-less (a val) (b val)) val
  (let (n (big-count a) r (big-room n) to (big-in r))
    (rec go (i 0 c 0) (if (< i n) (let (x (- (big-at a i) (big-at b i) c)) (do (big-set to i x) (go (+ i 1) (>> x 63)))) r))))
(closed (big-order (a val) (b val))
  (let (n (big-count a) m (big-count b))
    (if (!= n m) (if (< n m) -1 1)
      (rec go (i (- n 1)) (if (< i 0) 0 (let (x (big-at a i) y (big-at b i)) (if (= x y) (go (- i 1)) (< x y) -1 1)))))))
(def (big-compared (a val) (b val)) (let (s (big-minus a)) (if (!= s (big-minus b)) (if s -1 1) s (- 0 (big-order a b)) (big-order a b))))
;; a + b, or a - b if TURNED.
(closed (big-added (a val) (b val) turned) val
  (let (p (big-minus a) q (^ (big-minus b) turned))
    (if (= p q) (big-done (big-sum a b) p) (< (big-order a b) 0) (big-done (big-less b a) q) (big-done (big-less a b) p))))
(closed (big-product (a val) (b val)) val
  (let (n (big-count a) m (big-count b) r (big-room (+ n m)) to (big-in r))
    (rec clear (i 0) (if (< i (+ n m)) (do (big-set to i 0) (clear (+ i 1)))))
    (rec rows (j 0)
      (if (< j m)
        (let (y (big-at b j) to (+ to (<< j 2)) from (big-in a))
          (do (rec go (i 0 c 0) (if (< i n) (let (x (+ (* (big-word from i) y) (big-word to i) c)) (do (big-set to i x) (go (+ i 1) (>> x 32)))) (big-set to n c)))
              (rows (+ j 1))))))
    (big-done r (^ (big-minus a) (big-minus b)))))
;; |a| * 2^k, or the next whole number below a / 2^-k.
(closed (big-up (a val) k) val
  (let (n (big-count a) w (>> k 5) s (& k 31) m (if n (+ n w 1) 0) r (big-room m) to (big-in r))
    (rec go (i 0) (if (< i m) (do (big-set to i (if (< i w) 0 (let (j (- i w)) (>> (<< (| (<< (big-at a j) 32) (if j (big-at a (- j 1)) 0)) s) 32)))) (go (+ i 1))) r))))
(closed (big-down (a val) k) val
  (let (n (big-count a) w (min (>> k 5) n) s (& k 31) m (- n w) r (big-room (+ m 1)) to (big-in r) minus (big-minus a)
        lost (or (rec go (i 0) (and (< i w) (or (!= (big-at a i) 0) (go (+ i 1))))) (!= (& (big-at a w) (- (<< 1 s) 1)) 0)))
    (rec go (i 0) (if (< i m) (do (big-set to i (>> (| (big-at a (+ i w)) (<< (big-at a (+ i w 1)) 32)) s)) (go (+ i 1)))))
    (store8 r 8 m) (big-trim to) (if (and minus lost) (big-times to 1 1)) (big-done r minus)))
(def (big-shifted (a val) k) val (if (< k 0) (big-down a (- 0 k)) (big-done (big-up a k) (big-minus a))))
;; N without a sign divided by D, which has 32 bits.
(def (over-32 n d) (if (>= n 0) (/ n d) (let (q (<< (/ (>> n 1) d) 1)) (+ q (not (u< (- n (* q d)) d))))))
;; One digit of a quotient at a time (Knuth's D): what the highest digits say is never too small, and with the next one seldom too large. Gives the quotient, or what is left.
(closed (big-divided (a val) (b val) left) val
  (let (n (big-count b) m (- (big-count a) n))
    (if (= n 0) (range-fails "Division by zero")
      (< (big-order a b) 0) (if left a (big-room 0))
      (let (s (- 32 (bits-of (big-at b (- n 1)))) v (big-up b s) u (big-up a s) r (big-room (+ m 1)) to (big-in r) v (big-in v) top (big-word v (- n 1)) next (if (> n 1) (big-word v (- n 2)) 0))
        (rec go (j m)
          (if (>= j 0)
            (let (at (+ (big-in u) (<< j 2)) high (big-word at n) x (| (<< high 32) (big-word at (- n 1))) q (if (>= high top) 0xffffffff (over-32 x top))
                  q (rec fit (q q r (- x (* q top))) (if (and (> n 1) (u< r (<< 1 32)) (u< (| (<< r 32) (big-word at (- n 2))) (* q next))) (fit (- q 1) (+ r top)) q))
                  c (rec go (i 0 c 0) (if (< i n) (let (x (+ (* q (big-word v i)) c) d (- (big-word at i) (& x 0xffffffff))) (do (big-set at i d) (go (+ i 1) (+ (>> x 32) (>> d 63))))) c))
                  over (> c high))
              (do (big-set at n (- high c))
                  (if over (rec go (i 0 c 0) (if (< i n) (let (x (+ (big-word at i) (big-word v i) c)) (do (big-set at i x) (go (+ i 1) (>> x 32)))) (big-set at n (+ (big-word at n) c)))))
                  (big-set to j (- q over))
                  (go (- j 1))))))
        (if (not left) (big-done r (^ (big-minus a) (big-minus b)))
          (do (store8 u 8 n) (big-trim (big-in u)) (if s (big-shr (big-in u) s 0)) (big-done u (big-minus a))))))))
;; Below 0 all digits are turned, as if they went on without end, and one is added: the first that isn't nought takes it.
(def (big-turned w first) (& (if first (- 0 w) (^ w -1)) 0xffffffff))
(def (big-twos (b val) i first) (let (w (big-at b i)) (if (big-minus b) (big-turned w first) w)))
(closed (big-bitwise k (a val) (b val)) val
  (let (n (+ (max (big-count a) (big-count b)) 1) r (big-room n) to (big-in r))
    (rec go (i 0 p 1 q 1) (if (< i n) (do (big-set to i (bits-op k (big-twos a i p) (big-twos b i q))) (go (+ i 1) (and p (= (big-at a i) 0)) (and q (= (big-at b i) 0))))))
    (big-from-twos r (* 32 n) 1)))
;; The lowest BITS of R, turned back if they are signed and the highest is set.
(closed (big-from-twos (r val) bits signed) val
  (let (to (big-in r) n (>> (+ bits 31) 5) mask (if (& bits 31) (- (<< 1 (& bits 31)) 1) 0xffffffff) top (& (big-word to (- n 1)) mask)
        minus (and signed (& (>> top (& (- bits 1) 31)) 1)))
    (big-set to (- n 1) top)
    (if minus (do (rec go (i 0 first 1) (if (< i n) (let (w (big-word to i)) (do (big-set to i (big-turned w first)) (go (+ i 1) (and first (= w 0))))))) (big-set to (- n 1) (& (big-word to (- n 1)) mask))))
    (big-done r minus)))
(closed (big-cut (b val) bits signed) val
  (if (= bits 0) (big-room 0)
    (and (< (big-bits (big-in b)) bits) (or signed (not (big-minus b)))) b
    (let (n (>> (+ bits 31) 5) r (big-room n) to (big-in r))
      (rec go (i 0 first 1) (if (< i n) (do (big-set to i (big-twos b i first)) (go (+ i 1) (and first (= (big-at b i) 0))))))
      (big-from-twos r bits signed))))
(closed (big-power (a val) (b val)) val
  (let (bits (big-bits (big-in a)) n (big-low b))
    (if (big-minus b) (range-fails "Exponent must be non-negative")
      (= n 0) (if (big-count b) (big-room MOST-DIGITS) (big-of 1))
      (<= bits 1) (if (or (& n 1) (not (big-minus a))) a (big-added a a 1))
      (if (or (> (big-count b) 1) (> (* (- bits 1) n) (<< MOST-DIGITS 5))) (big-room MOST-DIGITS)
        (rec go (n n x a r (val 0))
          (let (r (if (not (& n 1)) r (= r 0) x (big-product r x))) (if (> n 1) (go (>> n 1) (big-product x x) r) r)))))))
(closed (big-math k (a val) (b val)) val
  (case k A-ADD (big-added a b 0) A-SUB (big-added a b 1) A-MUL (big-product a b) A-DIV (big-divided a b 0) A-MOD (big-divided a b 1) A-POW (big-power a b)
    (A-SHL A-SHR)
      (let (k (if (= k A-SHL) (big-minus b) (not (big-minus b))) n (if (> (big-count b) 1) (<< 1 40) (big-at b 0))) (if (= (big-count a) 0) a (big-shifted a (if k (- 0 n) n))))
    A-USHR (js-type-fails "BigInts have no unsigned right shift, use >> instead")
    A-UNM (big-done (big-added (big-room 0) a 1) (not (big-minus a)))
    A-BNOT (big-added (big-math A-UNM a a) (big-of 1) 1)
    (big-bitwise k a b)))

;; NUMBERS AND TEXTS
(def (big-float-of (b val)) val (let (x (big-float (big-in b) 0 0)) (short-form (if (big-minus b) (fneg x) x))))
;; X is whole.
(closed (big-of-float (x num)) val
  (let (w (int x) e (- (& (>> w 52) 2047) 1075) m (big-of-word (| (& w (- (<< 1 52) 1)) (<< 1 52)))) (if (f= x 0.0) (big-room 0) (big-done (big-shifted m e) (f< x 0.0)))))
(closed (big-text (b val) radix) val
  (let (each (- (bits-of radix) 1) size (+ (/ (big-bits (big-in b)) each) 3) c (big-up b 0) s (str-room size) from (+ (int s) BYTES) c (big-in c))
    (big-trim c)
    (let (p (rec go (p (+ from size)) (let (d (big-over c radix)) (do (store1 p -1 (+ d (if (< d 10) '0' 87))) (if (load8 c 0) (go (- p 1)) (- p 1))))) p (if (big-minus b) (do (store1 p -1 '-') (- p 1)) p) at (- p from))
      (str-part s at (- size at)))))
;; The number whose digits stand in P..END, outside the heap or in text S from P on; 0: that is none. In the program's text `_` may stand between two.
(closed (big-read (s val) p end radix) val
  (let (n (- end p) b (big-room (+ (>> (* n (bits-of (- radix 1))) 5) 1)) to (big-in b) at (pointer (if (= s 0) p (+ (int s) BYTES p))))
    (store8 to 0 0)
    (if (rec go (i 0)
          (if (= i n) n
            (let (c (load1 (+ at i) 0) d (js-digit c)) (if (< d radix) (do (big-times to radix d) (go (+ i 1))) (and (= c '_') (= s 0)) (go (+ i 1)) 0))))
      (big-done b 0) (val 0))))
(def (text-radix (s val)) (if (= (byte-or-0 s 0) '0') (case (| (byte-or-0 s 1) 32) 'x' 16 'o' 8 'b' 2 0) 0))
;; The number that a text writes. Lua reads some texts with letters in them as numbers that JavaScript doesn't, and the other way round.
(closed (js-text-number (x val)) val
  (let (x (flat x) n (str-len x))
    (if (rec go (i 0) (and (< i n) (let (c (str-byte x i)) (or (and (>= c 'A') (!= (| c 32) 'e')) (go (+ i 1))))))
      (if (wide? x) (val 0)
        (let (s (trimmed x 3) n (str-len s) radix (text-radix s) b (if (and radix (> n 2)) (big-read s 2 n radix) (val 0)) c (byte-or-0 s 0) sign (or (= c '-') (= c '+')))
          (if (!= b 0) (big-float-of b) (str-same (str-part s sign (- n sign)) (str-text "Infinity")) (num-val (if (= c '-') (fneg (num F-INF)) (num F-INF))) (num-val (num F-NAN)))))
      (text-number x))))
(closed (big-of-text (s val)) val
  (let (s (trimmed s 3) n (str-len s) c (byte-or-0 s 0) radix (text-radix s))
    (if (= n 0) (big-room 0) radix (big-read s 2 n radix)
      (let (sign (or (= c '-') (= c '+')) b (big-read s sign n 10)) (if (and (!= b 0) (= c '-')) (big-done b 1) b)))))
(closed (js-big-literal p end) val
  (let (c (load1 p 1) radix (if (= (load1 p 0) '0') (case (| c 32) 'x' 16 'o' 8 'b' 2 10) 10)) (let (b (big-read (val 0) (int (if (= radix 10) p (+ p 2))) (int end) radix)) (if (= b 0) b (do (name-said (name-of "BigInt")) (lasting b))))))

(def (js-plain-op k (a val) (b val)) val
  (if (= k A-MOD) (js-mod-plain a b) (= k A-USHR) (js-ushr-of (js-bits-plain a) (js-bits-plain b))
    (or (u< (- k A-BAND) 5) (= k A-BNOT)) (js-bits-of k (js-bits-plain a) (js-bits-plain b)) (js-mixed-plain k a b)))
;; WHAT THE OPERATIONS DO where one of the two may be a big number or an object that stands for one.
(rare (js-type-fails text) val (thrown (js-error-object (loadv ROOTS R-TYPE-ERROR-PROTO) (str-text text))))
(rare (js-big-mixed k (a val) (b val)) val
  (let (add (= k A-ADD) x (if add (js-plain-any a) (js-plain a)) y (if add (js-plain-any b) (js-plain b)))
    (if (and add (or (str? x) (str? y))) (str-added (js-as-text x) (js-as-text y))
      (big? x) (if (big? y) (big-math k x y) (js-type-fails "Cannot mix BigInt and other types, use explicit conversions"))
      (big? y) (js-type-fails "Cannot mix BigInt and other types, use explicit conversions")
      (js-plain-op k x y))))
;; What a program that names such numbers reckons with: the usual operations don't ask for them.
(def (js-big-add (f val) (a val) (b val)) val (if (or (and (number? a) (number? b)) (and (str? a) (str? b))) (lua-add a b) (js-big-mixed A-ADD a b)))
(def (js-big-sub (f val) (a val) (b val)) val (if (and (number? a) (number? b)) (lua-sub a b) (js-big-mixed A-SUB a b)))
(def (js-big-mul (f val) (a val) (b val)) val (if (and (number? a) (number? b)) (lua-mul a b) (js-big-mixed A-MUL a b)))
(def (js-big-div (f val) (a val) (b val)) val (if (and (number? a) (number? b)) (lua-div a b) (js-big-mixed A-DIV a b)))
(def (js-big-mod (f val) (a val) (b val)) val (if (and (number? a) (number? b)) (lua-mod a b) (js-big-mixed A-MOD a b)))
(def (js-big-pow (f val) (a val) (b val)) val (if (and (number? a) (number? b)) (lua-pow a b) (js-big-mixed A-POW a b)))
(def (js-big-and (f val) (a val) (b val)) val (if (and (number? a) (number? b)) (lua-band a b) (js-big-mixed A-BAND a b)))
(def (js-big-or (f val) (a val) (b val)) val (if (and (number? a) (number? b)) (lua-bor a b) (js-big-mixed A-BOR a b)))
(def (js-big-xor (f val) (a val) (b val)) val (if (and (number? a) (number? b)) (lua-bxor a b) (js-big-mixed A-BXOR a b)))
(def (js-big-shl (f val) (a val) (b val)) val (if (and (number? a) (number? b)) (lua-shl a b) (js-big-mixed A-SHL a b)))
(def (js-big-shr (f val) (a val) (b val)) val (if (and (number? a) (number? b)) (lua-shr a b) (js-big-mixed A-SHR a b)))
(def (js-big-ushr (f val) (a val) (b val)) val (if (and (number? a) (number? b)) (js-ushr a b) (js-big-mixed A-USHR a b)))
(def (js-big-unm (f val) (a val)) val (if (number? a) (lua-unm a) (js-big-mixed A-UNM a a)))
(def (js-big-not (f val) (a val)) val (if (number? a) (lua-bnot a) (js-big-mixed A-BNOT a a)))
;; What does the work of operation OP, if not the operation itself, or 0.
(def (js-helper op)
  (if (load8 BIGS 0) (case op lua-add js-big-add lua-sub js-big-sub lua-mul js-big-mul lua-div js-big-div lua-mod js-big-mod lua-pow js-big-pow lua-band js-big-and lua-bor js-big-or lua-bxor js-big-xor lua-shl js-big-shl lua-shr js-big-shr js-ushr js-big-ushr lua-unm js-big-unm lua-bnot js-big-not 0)
    (= op lua-pow) js-power 0))
;; How A stands to B: -1, 0 or 1, and 2 if they can't be compared.
(closed (big-against (a val) (b val))
  (if (big? b) (big-compared a b)
    (str? b) (let (b (big-of-text (flat b))) (if (= b 0) 2 (big-compared a b)))
    (let (x (js-float b))
      (if (not (f= x x)) 2 (odd-num x) (if (f< x 0.0) 1 -1)
        (let (down (floor x) c (big-compared a (big-of-float down))) (if (and (= c 0) (f< down x)) -1 c))))))
(rare (js-big-less (a val) (b val) or-same)
  (let (x (js-plain a) y (js-plain b))
    (if (and (str? x) (str? y)) (less-text x y or-same)
      (big? x) (let (c (big-against x y)) (if or-same (<= c 0) (< c 0)))
      (big? y) (let (c (big-against y x)) (and (!= c 2) (if or-same (>= c 0) (> c 0))))
      (less-mixed x y or-same))))
(rare (js-big-eq (a val) (b val))
  (if (and (js-object? a) (js-object? b)) (= a b)
    (let (x (js-plain-any a) y (js-plain-any b)) (if (big? x) (and (not (js-nullish? y)) (= (big-against x y) 0)) (big? y) (and (not (js-nullish? x)) (= (big-against y x) 0)) (js-eq-other x y)))))

;; THE LIBRARY
(rare (big-refused (x val)) val (str-join (str-text "Cannot convert ") (str-join (js-text x 0) (str-text " to a BigInt"))))
;; As a big number what stands for one: a number doesn't, as some of them have none.
(closed (js-to-big (x val)) val
  (let (x (js-plain x))
    (if (big? x) x (= (tag-of x) T-BOOL) (big-of (= x TRUE))
      (and (str? x) (not (js-symbol-text? x))) (let (b (big-of-text (flat x))) (if (= b 0) (thrown (js-error-object (loadv ROOTS R-SYNTAX-PROTO) (big-refused x))) b))
      (thrown (js-error-object (loadv ROOTS R-TYPE-ERROR-PROTO) (big-refused x))))))
(closed (js-big-int (f val) (self val) (x val)) val
  (let (x (js-plain x))
    (if (int? x) (big-of (int-of x))
      (float? x) (if (and (not (odd-num (num-of x))) (f= (floor (num-of x)) (num-of x))) (big-of-float (num-of x))
                   (thrown (js-error-object (loadv ROOTS R-RANGE-PROTO) (str-join (str-text "The number ") (str-join (js-text x 1) (str-text " cannot be converted to a BigInt because it is not an integer"))))))
      (js-to-big x))))
(def (js-big-cut (bits val) (x val) signed) val (let (n (js-integer-wide (js-number bits))) (if (u< n (<< 1 53)) (big-cut (js-to-big x) n signed) (range-fails "Invalid value: not (convertible to) a safe integer"))))
(closed (js-as-int (f val) (self val) (bits val) (x val)) val (js-big-cut bits x 1))
(closed (js-as-uint (f val) (self val) (bits val) (x val)) val (js-big-cut bits x 0))
