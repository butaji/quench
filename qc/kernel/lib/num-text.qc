; num-text.qc: exact number text and parsing for IEEE doubles, the one home for Lua and JS (on f64.qc).
; Bignums: non-negative ints as little-endian lists of base-2^28 limbs; zero is (); results are normalized.
;   (big-of-int n) (big-norm a) (big-zero? a) (big-len a) (big-add a b) (big-sub a b) (a >= b)
;   (big-cmp a b) -> -1 0 1, (big-mul-small a k) (k < 2^28), (big-shl a k) (a * 2^k), (big-pow10 k)
;   (big-bits a) (big-to-int a) (big-divmod a b) -> (q . r) by shift and subtract.
; Digits: DIGITS is a list of ints 0..9; the value is 0.D1..Dk x 10^N.
;   (float-shortest x)   x > 0: shortest digits that read back as x, nearest, ties to even; no trailing zeros.
;   (float-digits x p)   exactly p digits, the exact value rounded half-even; carry 9.99 -> 10.0 adjusts N.
;                        x = 0 gives p zeros with N = 1.
;   (float-fixed x f)    exact value rounded half-even to f fractional digits; DIGITS may be shorter than N+f
;                        (the missing low digits are zeros). Zero, or a value that rounds to 0, gives ((0) . 1).
; Text: (text->float s i j) the numeral in bytes [i,j) of symbol s, or () when it is not one.
;   (fmt-e x prec upper) (fmt-f x prec) (fmt-g x prec upper) (num-text-js x) (int-text n): symbols.
(define big-mask 268435455)
(define (big-of-int n) (if (= n 0) (quote ()) (%cons (%and n big-mask) (big-of-int (%shr n 28)))))
; the low limb of a, 0 when a is empty
(define (big-limb a) (if (%null? a) 0 (%car a)))
; a without its low limb
(define (big-rest a) (if (%null? a) a (%cdr a)))
; is a zero (normalized)
(define (big-zero? a) (if (%null? a) #t #f))
; number of limbs
(define (big-len a) (if (%null? a) 0 (+ 1 (big-len (%cdr a)))))
; drop high zero limbs
(define (big-norm a)
  (if (%null? a) a
      (let ((r (big-norm (%cdr a))))
        (if (%and (%null? r) (= (%car a) 0)) (quote ()) (%cons (%car a) r)))))
; a + b + carry c
(define (big-add-c a b c)
  (if (%and (%null? a) (%null? b))
      (if (= c 0) (quote ()) (%cons c (quote ())))
      (let ((s (+ (+ (big-limb a) (big-limb b)) c)))
        (%cons (%and s big-mask) (big-add-c (big-rest a) (big-rest b) (%shr s 28))))))
; a + b
(define (big-add a b) (big-add-c a b 0))
; a - b - borrow br, not normalized (a >= b)
(define (big-sub-b a b br)
  (if (%null? a) (quote ())
      (let ((d (- (- (big-limb a) (big-limb b)) br)))
        (if (< d 0) (%cons (+ d 268435456) (big-sub-b (big-rest a) (big-rest b) 1))
            (%cons d (big-sub-b (big-rest a) (big-rest b) 0))))))
; a - b, a >= b
(define (big-sub a b) (big-norm (big-sub-b a b 0)))
; compare the high limbs first (recursion returns after the tail)
(define (big-cmp-same a b)
  (if (%null? a) 0
      (let ((c (big-cmp-same (%cdr a) (%cdr b))))
        (if (= c 0) (if (< (%car a) (%car b)) -1 (if (< (%car b) (%car a)) 1 0)) c))))
; compare: -1, 0 or 1
(define (big-cmp a b)
  (let ((la (big-len a)) (lb (big-len b)))
    (if (< la lb) -1 (if (< lb la) 1 (big-cmp-same a b)))))
; a * k + carry c
(define (big-mul-c a k c)
  (if (%null? a) (if (= c 0) (quote ()) (%cons c (quote ())))
      (let ((s (+ (* (%car a) k) c))) (%cons (%and s big-mask) (big-mul-c (%cdr a) k (%shr s 28))))))
; a * k, k < 2^28
(define (big-mul-small a k) (big-norm (big-mul-c a k 0)))
; a with n zero limbs below it
(define (big-pad n a) (if (= n 0) a (if (%null? a) a (%cons 0 (big-pad (- n 1) a)))))
; a * 2^k
(define (big-shl a k) (big-pad (%div k 28) (big-mul-small a (%shl 1 (%rem k 28)))))
; 10^k as an int, k < 9
(define (big-ipow10 k) (if (= k 0) 1 (* 10 (big-ipow10 (- k 1)))))
; a * 10^k
(define (big-mul-pow10 a k)
  (if (< k 8) (big-mul-small a (big-ipow10 k)) (big-mul-pow10 (big-mul-small a 100000000) (- k 8))))
; 10^k
(define (big-pow10 k) (big-mul-pow10 (quote (1)) k))
; the top limb of a nonzero a
(define (big-last a) (if (%null? (%cdr a)) (%car a) (big-last (%cdr a))))
; bit length of an int >= 0
(define (int-bits n) (if (= n 0) 0 (+ 1 (int-bits (%shr n 1)))))
; bit length of a
(define (big-bits a) (if (%null? a) 0 (+ (* 28 (- (big-len a) 1)) (int-bits (big-last a)))))
; the value of a as an int (must fit)
(define (big-to-int a) (if (%null? a) 0 (+ (%car a) (%shl (big-to-int (%cdr a)) 28))))
; (digit . remainder) of a < 10 s
(define (big-digit-up a s d) (if (< (big-cmp a s) 0) (%cons d a) (big-digit-up (big-sub a s) s (+ d 1))))
; (d . rem) of a / s for a < 10 s
(define (big-digit a s) (big-digit-up a s 0))
; helper of big-divmod: quotient bits from k down to 0
(define (big-div-down r b k q)
  (if (< k 0) (%cons q r)
      (let ((t (big-shl b k)))
        (if (< (big-cmp r t) 0) (big-div-down r b (- k 1) q)
            (big-div-down (big-sub r t) b (- k 1) (big-add q (big-shl (quote (1)) k)))))))
; (q . r) of a / b by shift and subtract (b nonzero)
(define (big-divmod a b)
  (let ((k (- (big-bits a) (big-bits b)))) (big-div-down a b (if (< k 0) 0 k) (quote ()))))

; ---- digits of a double: v = f 2^e, Burger and Dybvig free-format bounds ----
(define (num-nth xs i) (if (= i 0) (%car xs) (num-nth (%cdr xs) (- i 1))))
; n zero digits
(define (num-zeros n) (if (< n 1) (quote ()) (%cons 0 (num-zeros (- n 1)))))
; digits 1 then n-1 zeros (n digits)
(define (num-lead n) (if (< n 1) (quote (1)) (%cons 1 (num-zeros (- n 1)))))
; first element, 0 when empty
(define (num-head xs) (if (%null? xs) 0 (%car xs)))
; helper of num-rev
(define (num-rev-go xs acc) (if (%null? xs) acc (num-rev-go (%cdr xs) (%cons (%car xs) acc))))
; reverse a list
(define (num-rev xs) (num-rev-go xs (quote ())))
; drop leading elements equal to z
(define (num-trim xs z) (if (%null? xs) xs (if (= (%car xs) z) (num-trim (%cdr xs) z) xs)))
; length of a list
(define (num-len xs) (if (%null? xs) 0 (+ 1 (num-len (%cdr xs)))))
; v = f 2^e as (R . S)
(define (float-rs f e)
  (if (< e 0) (%cons (big-of-int f) (big-shl (quote (1)) (- 0 e)))
      (%cons (big-shl (big-of-int f) e) (quote (1)))))
; (r s m+ m-) with v = r/s and the gaps m+/s, m-/s; the gap below is half at a power of two
(define (float-bounds f e)
  (let ((bf (big-of-int f)))
    (if (if (= e -1074) 0 (= f 4503599627370496))
        (if (< e 0) (list (big-shl bf 2) (big-shl (quote (1)) (- 2 e)) (quote (2)) (quote (1)))
            (list (big-shl bf (+ e 2)) (quote (4)) (big-shl (quote (1)) (+ e 1)) (big-shl (quote (1)) e)))
        (if (< e 0) (list (big-shl bf 1) (big-shl (quote (1)) (- 1 e)) (quote (1)) (quote (1)))
            (list (big-shl bf (+ e 1)) (quote (2)) (big-shl (quote (1)) e) (big-shl (quote (1)) e))))))
; a lower bound for the decimal exponent of v: floor(log10 v) >= k0
(define (float-k0 f e) (- (%f2i (ffloor (%fmul (%i2f (+ e (- (int-bits f) 1))) 0.30102999566398120))) 1))
; (r m+ m-) and s scaled by 10^-k: the list (r s m+ m-) of v / 10^k
(define (big-at r s mp mm k)
  (if (< k 0)
      (list (big-mul-pow10 r (- 0 k)) s (big-mul-pow10 mp (- 0 k)) (big-mul-pow10 mm (- 0 k)))
      (list r (big-mul-pow10 s k) mp mm)))
; the least k' >= k with (r+m+)/s < 10^k' (hi = 1) or <= 10^k' (hi = 0)
(define (float-fix r s mp mm k hi)
  (let ((sc (big-at r s mp mm k)))
    (let ((c (big-cmp (big-add (num-nth sc 0) (num-nth sc 2)) (num-nth sc 1))))
      (if (if (= hi 1) (>= c 0) (> c 0)) (float-fix r s mp mm (+ k 1) hi) k))))
; round d up when the remainder passes half (ties to even)
(define (float-tie d r s acc)
  (let ((c (big-cmp (big-shl r 1) s)))
    (%cons (if (if (= c 0) (%and d 1) (> c 0)) (+ d 1) d) acc)))
; B&D free-format digits of r/s (bounds mp, mm; ok = f even); reversed into acc, stops on the last digit
(define (float-gen r s mp mm ok acc)
  (let ((dr (big-digit (big-mul-small r 10) s)) (mp2 (big-mul-small mp 10)) (mm2 (big-mul-small mm 10)))
    (let ((d (%car dr)) (rr (%cdr dr)))
      (let ((c1 (big-cmp rr mm2)) (c2 (big-cmp (big-add rr mp2) s)))
        (let ((t1 (if (= ok 1) (<= c1 0) (< c1 0))) (t2 (if (= ok 1) (>= c2 0) (> c2 0))))
          (cond ((if (= t1 0) (= t2 0) 0) (float-gen rr s mp2 mm2 ok (%cons d acc)))
                ((= t2 0) (%cons d acc))
                ((= t1 0) (%cons (+ d 1) acc))
                (else (float-tie d rr s acc))))))))
; shortest digits and N for f 2^e
(define (float-short f e)
  (let ((ok (%eq (%and f 1) 0)) (b (float-bounds f e)))
    (let ((k (float-fix (num-nth b 0) (num-nth b 1) (num-nth b 2) (num-nth b 3) (float-k0 f e) ok)))
      (let ((sc (big-at (num-nth b 0) (num-nth b 1) (num-nth b 2) (num-nth b 3) k)))
        (%cons (num-rev (num-trim (float-gen (num-nth sc 0) (num-nth sc 1) (num-nth sc 2) (num-nth sc 3) ok (quote ())) 0)) k)))))
; shortest digits of x > 0
(define (float-shortest x)
  (let ((fe (fdecompose x))) (float-short (%car fe) (%cdr fe))))
; x > 0 as (r s N): r/s = x / 10^N in [0.1, 1)
(define (float-scaled x)
  (let ((fe (fdecompose x)))
    (let ((rs (float-rs (%car fe) (%cdr fe))))
      (let ((k (float-fix (%car rs) (%cdr rs) (quote ()) (quote ()) (float-k0 (%car fe) (%cdr fe)) 1)))
        (let ((sc (big-at (%car rs) (%cdr rs) (quote ()) (quote ()) k)))
          (list (num-nth sc 0) (num-nth sc 1) k))))))
; n digits of r/s onto the reversed acc: (acc . remainder)
(define (float-emit r s n acc)
  (if (= n 0) (%cons acc r)
      (let ((dr (big-digit (big-mul-small r 10) s)))
        (float-emit (%cdr dr) s (- n 1) (%cons (%car dr) acc)))))
; reversed digits + 1: (new . carry)
(define (num-inc ds)
  (if (%null? ds) (%cons (quote ()) 1)
      (if (= (%car ds) 9)
          (let ((r (num-inc (%cdr ds)))) (%cons (%cons 0 (%car r)) (%cdr r)))
          (%cons (%cons (+ (%car ds) 1) (%cdr ds)) 0))))
; half-even: bump the reversed digits when the rest r/s passes one half
(define (float-round acc r s)
  (let ((c (big-cmp (big-shl r 1) s)))
    (if (if (= c 0) (= (%and (num-head acc) 1) 1) (> c 0)) (num-inc acc) (%cons acc 0))))
; p digits of r/s (forward), rounded; a carry gives 1 0..0 with k + 1
(define (float-round-to r s p k)
  (let ((ac (float-emit r s p (quote ()))))
    (let ((rc (float-round (%car ac) (%cdr ac) s)))
      (if (= (%cdr rc) 1) (%cons (num-lead p) (+ k 1)) (%cons (num-rev (%car rc)) k)))))
; exactly p digits of x (x >= 0), half-even; zero gives p zeros, N = 1
(define (float-digits x p)
  (if (%feq x 0.0) (%cons (num-zeros p) 1)
      (let ((sc (float-scaled x))) (float-round-to (num-nth sc 0) (num-nth sc 1) p (num-nth sc 2)))))
; digits of x (x >= 0) rounded half-even to f fractional digits
(define (float-fixed x f)
  (if (%feq x 0.0) (%cons (quote (0)) 1)
      (let ((sc (float-scaled x)))
        (let ((p (+ (num-nth sc 2) f)))
          (if (< p 0) (%cons (quote (0)) 1)
              (let ((dn (float-round-to (num-nth sc 0) (num-nth sc 1) p (num-nth sc 2))))
                (if (%null? (%car dn)) (%cons (quote (0)) 1) dn)))))))

; ---- parsing: correctly rounded D 10^E ----
(define (num-lg b) (%div (* b 30103) 100000))
; first guess of the binary scale for A / B
(define (num-u0 A B) (let ((u (- (- (big-bits A) (big-bits B)) 53))) (if (< u -1074) -1074 u)))
; A / (B 2^u) as (A' . B') with the 2^u moved to the side that keeps integers
(define (num-ab A B u) (if (< u 0) (%cons (big-shl A (- 0 u)) B) (%cons A (big-shl B u))))
; floor(A / (B 2^u)) as an int
(define (num-quot A B u) (let ((ab (num-ab A B u))) (big-to-int (%car (big-divmod (%car ab) (%cdr ab))))))
; the u whose quotient lies in [2^52, 2^53), or -1074 for subnormals
(define (num-fit A B u)
  (let ((q (num-quot A B u)))
    (cond ((>= q 9007199254740992) (num-fit A B (+ u 1)))
          ((if (< q 4503599627370496) (> u -1074) 0) (num-fit A B (- u 1)))
          (else u))))
; A / (B 2^u) rounded half-even to an integer
(define (num-q A B u)
  (let ((ab (num-ab A B u)))
    (let ((qr (big-divmod (%car ab) (%cdr ab))))
      (let ((q (big-to-int (%car qr))) (up (big-cmp (big-shl (%cdr qr) 1) (%cdr ab))))
        (+ q (if (if (= up 0) (%and q 1) (> up 0)) 1 0))))))
; |D 10^E| correctly rounded, E in a small range
(define (num-val D E)
  (let ((A (if (< E 0) D (big-mul-pow10 D E))) (B (if (< E 0) (big-pow10 (- 0 E)) (quote (1)))))
    (let ((u (num-fit A B (num-u0 A B))))
      (fscale (%i2f (num-q A B u)) u))))
; the signed double of D 10^E; out-of-range values short-cut to infinity or zero
(define (num-make neg D E)
  (let ((b (big-bits D)))
    (let ((m (cond ((%null? D) 0.0)
                   ((> (+ (num-lg (- b 1)) E) 310) FINF)
                   ((< (+ (num-lg b) E) -330) 0.0)
                   (else (num-val D E)))))
      (if neg (fneg m) m))))
; byte p of symbol s below j, -1 past it
(define (num-at s p j) (if (< p j) (%symbyte s p) -1))
; is c an ASCII digit (1 or 0)
(define (num-digit? c) (if (< c 48) 0 (if (< 57 c) 0 1)))
; is c + or - (1 or 0)
(define (num-sign? c) (if (= c 43) 1 (= c 45)))
; first index >= p below j that is not a digit
(define (num-skip s p j) (if (num-digit? (num-at s p j)) (num-skip s (+ p 1) j) p))
; the end of the optional exponent that starts at p: p when absent, -1 when malformed
(define (num-exp-end s p j)
  (if (if (= (num-at s p j) 101) 1 (= (num-at s p j) 69))
      (let ((q (if (num-sign? (num-at s (+ p 1) j)) (+ p 2) (+ p 1))))
        (if (= (num-skip s q j) q) -1 (num-skip s q j)))
      p))
; helper of num-expo: the digits from p, saturated
(define (num-expo-go s p j acc)
  (if (num-digit? (num-at s p j))
      (num-expo-go s (+ p 1) j (if (< acc 100000000) (+ (* acc 10) (- (num-at s p j) 48)) acc))
      acc))
; the exponent of the e part at p (0 when none), saturated near 10^9
(define (num-expo s p j)
  (let ((c (num-at s p j)))
    (if (if (= c 101) 1 (= c 69))
        (let ((sg (num-at s (+ p 1) j)))
          (let ((v (num-expo-go s (if (num-sign? sg) (+ p 2) (+ p 1)) j 0)))
            (if (= sg 45) (- 0 v) v)))
        0)))
; the decimal digits of [p,end) except index skip, as a bignum
(define (num-mant s p end skip acc)
  (cond ((= p end) acc)
        ((= p skip) (num-mant s (+ p 1) end skip acc))
        (else (num-mant s (+ p 1) end skip (big-add (big-mul-small acc 10) (big-of-int (- (%symbyte s p) 48)))))))
; the numeral in bytes [i,j) of s, correctly rounded; () when not a numeral
(define (text->float s i j)
  (let ((p0 (if (num-sign? (num-at s i j)) (+ i 1) i)))
    (let ((p1 (num-skip s p0 j)))
      (let ((dot (if (= (num-at s p1 j) 46) 1 0)))
        (let ((p2 (if (= dot 1) (num-skip s (+ p1 1) j) p1)))
          (if (if (< 0 (- (- p2 p0) dot)) (= (num-exp-end s p2 j) j) 0)
              (num-make (= (num-at s i j) 45) (num-mant s p0 p2 (if (= dot 1) p1 -1) (quote ()))
                        (- (num-expo s p2 j) (- (- p2 p1) dot)))
              (quote ())))))))

; ---- text out: symbols built from code lists ----
(define (num-bytes-from s i) (let ((c (%symbyte s i))) (if (< c 0) (quote ()) (%cons c (num-bytes-from s (+ i 1))))))
; xs followed by ys
(define (num-app xs ys) (if (%null? xs) ys (%cons (%car xs) (num-app (%cdr xs) ys))))
; byte codes of digits
(define (num-codes ds) (if (%null? ds) (quote ()) (%cons (+ 48 (%car ds)) (num-codes (%cdr ds)))))
; codes of the n digits from index j of ds (0 outside it)
(define (num-dig-run ds j n) (if (< j 0) (num-zero-run ds j n) (num-dig-from (num-drop ds j) n)))
; zero codes up to index 0, then the digits from there
(define (num-zero-run ds j n)
  (cond ((= n 0) (quote ())) ((= j 0) (num-dig-from ds n)) (else (%cons 48 (num-zero-run ds (+ j 1) (- n 1))))))
(define (num-drop ds j) (if (if (= j 0) #t (%null? ds)) ds (num-drop (%cdr ds) (- j 1))))
; codes of the n digits at the front of ds (0 past its end)
(define (num-dig-from ds n)
  (if (= n 0) (quote ()) (%cons (+ 48 (if (%null? ds) 0 (%car ds))) (num-dig-from (if (%null? ds) ds (%cdr ds)) (- n 1)))))
; drop trailing zero codes
(define (num-untail cs) (num-rev (num-trim (num-rev cs) 48)))
; a "." code before non-empty codes
(define (num-dot cs) (if (%null? cs) cs (%cons 46 cs)))
; helper of num-int-codes
(define (num-int-go n acc)
  (let ((r (%rem n 10)))
    (let ((acc2 (%cons (+ 48 (if (< r 0) (- 0 r) r)) acc)) (m (%div n 10)))
      (if (= m 0) acc2 (num-int-go m acc2)))))
; byte codes of the decimal int n
(define (num-int-codes n) (if (< n 0) (%cons 45 (num-int-go n (quote ()))) (num-int-go n (quote ()))))
; the decimal text of int n as a symbol
(define (int-text n) (%symbytes (num-int-codes n)))
; sign and exponent digits (two at least when pad)
(define (num-exp-codes X pad)
  (let ((a (if (< X 0) (- 0 X) X)))
    (%cons (if (< X 0) 45 43) (if (if pad (< a 10) 0) (%cons 48 (num-int-codes a)) (num-int-codes a)))))
; is x negative, including -0.0
(define (num-neg? x) (if (%flt x 0.0) #t (fneg0? x)))
; a "-" code when neg
(define (num-sign neg) (if neg (quote (45)) (quote ())))
; "nan", "inf" or "-inf" for those values, else #f
(define (num-special x) (if (fnan? x) "nan" (if (finf? x) (if (%flt x 0.0) "-inf" "inf") #f)))
; C %.<prec>e (upper: %E) as a symbol
(define (fmt-e x prec upper)
  (let ((sp (num-special x)))
    (if sp sp
        (let ((sc (float-digits (fabs x) (+ prec 1))))
          (let ((ds (%car sc)))
            (%symbytes (num-app (num-sign (num-neg? x))
                       (%cons (+ 48 (%car ds))
                              (num-app (if (< 0 prec) (%cons 46 (num-codes (%cdr ds))) (quote ()))
                                       (%cons (if upper 69 101) (num-exp-codes (- (%cdr sc) 1) 1)))))))))))
; C %.<prec>f as a symbol
(define (fmt-f x prec)
  (let ((sp (num-special x)))
    (if sp sp
        (let ((sc (float-fixed (fabs x) prec)))
          (%symbytes (num-app (num-sign (num-neg? x))
                     (num-app (if (< 0 (%cdr sc)) (num-dig-run (%car sc) 0 (%cdr sc)) (quote (48)))
                              (if (< 0 prec) (%cons 46 (num-dig-run (%car sc) (%cdr sc) prec)) (quote ())))))))))
; C %.<prec>g (prec 0 means 1; trailing zeros stripped) as a symbol
(define (fmt-g x prec upper)
  (let ((sp (num-special x)))
    (if sp sp
        (let ((pp (if (< prec 1) 1 prec)))
          (let ((sc (float-digits (fabs x) pp)))
            (let ((ds (%car sc)) (X (- (%cdr sc) 1)))
              (%symbytes (num-app (num-sign (num-neg? x))
                (if (if (< X -4) 1 (>= X pp))
                    (num-app (%cons (+ 48 (%car ds)) (num-dot (num-untail (num-codes (%cdr ds)))))
                             (%cons (if upper 69 101) (num-exp-codes X 1)))
                    (num-app (if (< 0 (+ X 1)) (num-dig-run ds 0 (+ X 1)) (quote (48)))
                             (num-dot (num-untail (num-dig-run ds (+ X 1) (- pp (+ X 1)))))))))))))))
; ECMAScript Number::toString(10) for the digits sc = (DIGITS . n)
(define (num-js sc)
  (let ((ds (%car sc)) (n (%cdr sc)))
    (let ((k (num-len ds)))
      (cond ((if (<= k n) (<= n 21) 0) (num-dig-run ds 0 n))
            ((if (< 0 n) (<= n 21) 0) (num-app (num-dig-run ds 0 n) (%cons 46 (num-dig-run ds n (- k n)))))
            ((if (< -6 n) (<= n 0) 0) (num-app (%cons 48 (%cons 46 (num-codes (num-zeros (- 0 n))))) (num-codes ds)))
            (else (num-app (%cons (+ 48 (%car ds)) (num-dot (num-dig-run ds 1 (- k 1))))
                           (%cons 101 (num-exp-codes (- n 1) 0))))))))
; ECMAScript Number.prototype.toString() as a symbol
(define (num-text-js x)
  (cond ((fnan? x) "NaN")
        ((finf? x) (if (%flt x 0.0) "-Infinity" "Infinity"))
        ((%feq x 0.0) "0")
        (else (%symbytes (num-app (num-sign (%flt x 0.0)) (num-js (float-shortest (fabs x))))))))
