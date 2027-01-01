;; NUMBERS AND TEXT, exact in both directions. A big whole number is a room of words: how many digits, then digits of 32 bits, lowest first.
(use "rt/str.qc")
(def (digit? c) (u< (- c '0') 10))
(form (int-val n) val (if (small? (int-word n)) (int-word n) (boxed-int n)))
(def (int? (v val)) (small? v))   ; 0 also for a boxed one: what asks has a slower way for those
(def (int-of (v val)) (if (small? v) (int48 v) (rarely (load8 v 8))))
;; A boxed number can escape where a round expects only immediate values.
(rare (boxed-int n) val (if (has-rounds?) (store8 HELD-FROM 0 0)) (let (b (allocate K-INT PLAIN 16 16)) (do (store8 b 8 n) b)))
(form (num-val (x num)) val (val (+ (int x) ONE-TAG)))
(def (float? (v val)) (u< (- (int v) ONE-TAG) (<< 0xfff9 TAG)))
(def (num-of (v val)) num (num (- (int v) ONE-TAG)))
(def (whole? (v val)) (if (int? v) 1 (float? v) 0 (boxed? v)))

(def BIG 12000)   ; formatting
(def (big-word b i) (load4 (+ b (<< i 2)) 8))
(def (big-set b i x) (store4 (+ b (<< i 2)) 8 x))
(def (big-start b n) (do (store8 b 0 2) (big-set b 0 n) (big-set b 1 (>> n 32)) (big-trim b)))
(def (big-trim b)
  (rec go (n (load8 b 0)) (if (and (> n 0) (= (big-word b (- n 1)) 0)) (go (- n 1)) (do (store8 b 0 n) 0))))
;; b = b * m + a, both below 2^32
(closed (big-times b m a)
  (let (n (load8 b 0))
    (rec go (i 0 a a)
      (if (< i n) (let (x (+ (* (big-word b i) m) a)) (do (big-set b i x) (go (+ i 1) (>> x 32))))
        a (do (big-set b n a) (store8 b 0 (+ n 1)) 0)
        0))))
;; b = b / m, m below 2^31; gives the rest
(closed (big-over b m)
  (rec go (i (- (load8 b 0) 1) r 0)
    (if (< i 0) (do (big-trim b) r)
      (let (x (| (<< r 32) (big-word b i))) (do (big-set b i (/ x m)) (go (- i 1) (% x m)))))))
;; b * m^k, or b / m^-k; gives 1 if a rest was left, or some before
(closed (big-by b m k some)
  (if (> k 0) (do (big-times b m 0) (big-by b m (- k 1) some))
    (< k 0) (big-by b m (+ k 1) (| some (!= (big-over b m) 0)))
    some))
;; b = b >> s, 1 <= s <= 31; gives 1 if any shifted-out bit was set, or some before
(closed (big-shr b s some)
  (let (n (load8 b 0) r (- 32 s) mask (- (<< 1 s) 1))
    (if (= n 0) some
      (let (some (| some (!= (& (big-word b 0) mask) 0)))
        (rec go (i 0)
          (if (< (+ i 1) n)
            (do (big-set b i (| (>> (big-word b i) s) (& (<< (big-word b (+ i 1)) r) 0xffffffff))) (go (+ i 1)))
            (do (big-set b i (>> (big-word b i) s)) (big-trim b) some)))))))
(closed (by-twos b k some)
  (if (> k 0) (let (s (min k 30)) (big-times b (<< 1 s) 0) (by-twos b (- k s) some))
    (< k 0) (let (s (min (- 0 k) 30)) (by-twos b (+ k s) (big-shr b s some)))
    some))
(def (by-tens b k some) (big-by b 10 (% k 9) (big-by b 1000000000 (/ k 9) some)))
;; b * 2^two * 10^ten, rounded to a whole number, a tie to the even one. This is all that reading and writing a number needs. The products come before
;; the quotients, and one more bit says at the end which half the rest is in.
(closed (big-scaled b two ten)
  (let (two (+ two 1) some (if (> two 0) (by-tens b ten (by-twos b two 0)) (by-twos b two (by-tens b ten 0))) low (& (big-word b 0) 3))
    (do (big-times b 1 (or (= low 3) (and (= low 1) some))) (big-shr b 1 0))))
(def (big-bits b) (let (n (load8 b 0)) (if (= n 0) 0 (+ (* 32 (- n 1)) (bits-of (big-word b (- n 1)))))))

;; the float nearest to b * 2^two * 10^ten: 53 bits of it, or fewer where the smallest floats lie
(def (fneg (x num)) num (f* x -1.0))
;; 800 decimal digits fit in 84 limbs (10^3 < 2^10). Scaling adds at most
;; 1075 binary and 309 decimal places, so 150 limbs plus the count suffice.
;; For hex, two + s <= 53 - n. Copy the count and ceil(n/64) words.
(closed (big-float b two ten) num
  (let (n (big-bits b) c (fresh 608))
    (if (= n 0) 0.0
      (rec go (s (min 1074 (- 53 n two (>>> (* ten 217706) 16))))
        (do (copy8 c b (>> (+ n 127) 6)) (big-scaled c (+ two s) ten)
          (let (m (| (big-word c 0) (if (> (load8 c 0) 1) (<< (big-word c 1) 32) 0)))
            (if (> m (<< 1 53)) (go (- s 1))
              (num (if (> (- 1074 s) 2045) 0x7ff0000000000000 (+ m (<< (- 1074 s) 52)))))))))))   ; m's highest bit goes on into the exponent

;; the number written in p..q, or nil. JS has no boxed ones, so nothing is made on the heap there.
(def (whole-read n) val (if (and JS (not (small? (int-word n)))) (num-val (float n)) (int-val n)))
(closed (number-in p q) val
  (let (neg (= (load1 p 0) '-') p (if (or neg (= (load1 p 0) '+')) (+ p 1) p))
    (if (>= p q) (val 0)
      (and (< (+ p 1) q) (= (load1 p 0) '0') (= (| (load1 p 1) 32) 'x')) (hex-in (+ p 2) q neg)
      (decimal-in p q neg))))
(def F-NAN (num 0x7ff8000000000000))
(def F-INF (num 0x7ff0000000000000))
(def (hex-digit c) (if (digit? c) (- c '0') (u< (- (| c 32) 'a') 6) (- (| c 32) 87) -1))
(def (hex-at p q) (if (>= p q) -1 (hex-digit (load1 p 0))))
(def (signed-num neg (x num)) val (num-val (if neg (fneg x) x)))
;; behind an e or p: the whole exponent, or a number too large for any when it is none
(def NO-POWER (<< 1 40))
(def (exponent-in p q)
  (let (neg (and (< p q) (= (load1 p 0) '-')) p (if (or neg (and (< p q) (= (load1 p 0) '+'))) (+ p 1) p))
    (if (>= p q) NO-POWER
      (rec go (p p n 0)
        (if (= p q) (if neg (- 0 n) n)
          (digit? (load1 p 0)) (go (+ p 1) (if (< n 100000000) (+ (* n 10) (- (load1 p 0) '0')) n))
          NO-POWER)))))
(closed (hex-in p q neg) val
  (rec go (p p n 0 e 0 digits 0 dot 0 some 0)
    (let (d (hex-at p q))
      (if (>= d 0)
          (if (u< n (<< 1 60)) (go (+ p 1) (| (<< n 4) d) (if dot (- e 4) e) 1 dot some) (go (+ p 1) (| n (!= d 0)) (if dot e (+ e 4)) 1 dot 1))
        (= digits 0) (if (and (< p q) (= (load1 p 0) '.') (not dot)) (go (+ p 1) n e digits 1 some) (val 0))
        (= p q) (if dot (scaled n e 0 neg) some (hex-whole q neg) (whole-read (if neg (- 0 n) n)))
        (and (= (load1 p 0) '.') (not dot)) (go (+ p 1) n e digits 1 some)
        (= (| (load1 p 0) 32) 'p') (let (x (exponent-in (+ p 1) q)) (if (= x NO-POWER) (val 0) (scaled n (+ e x) 0 neg)))
        (val 0)))))
(def (scaled n e ten neg) val (let (b (fresh 16)) (do (big-start b n) (signed-num neg (big-float b (max -5000 (min 5000 e)) ten)))))
;; a whole hexadecimal number too long for 64 bits wraps
(closed (hex-whole q neg) val
  (let (n (rec go (p (- q 1) k 0 n 0) (if (and (< k 64) (>= (hex-at p q) 0)) (go (- p 1) (+ k 4) (| n (<< (hex-at p q) k))) n))) (whole-read (if neg (- 0 n) n))))
(room POW10 184 pow10-start)
(def (pow10-start p)
  (rec go (i 0 x 1.0)
    (if (< i 23) (do (store8 (+ p (<< i 3)) 0 (int x)) (go (+ i 1) (f* x 10.0))))))
(def (pow10 k) num (num (load8 (+ POW10 (<< k 3)) 0)))
(def (decimal-power p q c)
  (if (= p q) 0 (= (| c 32) 'e') (exponent-in (+ p 1) q) NO-POWER))
(def (decimal-float n e neg) val
  (if (= n 0) (signed-num neg 0.0)
    (and (u< n (<< 1 53)) (>= e -22) (<= e 22))
      (let (x (float n))
        (signed-num neg (if (= e 0) x (> e 0) (f* x (pow10 e)) (f/ x (pow10 (- 0 e))))))
    (scaled n 0 (tens e) neg)))
;; The next digit would overflow. The prefix already holds 18 or 19 significant digits.
(rare (decimal-rest p q neg n e dot) val
  (let (b (fresh 344))
    (big-start b n)
    (rec go (p p e e dot dot long (if (u< n 1000000000000000000) 18 19))
      (let (c (if (< p q) (load1 p 0) 0))
        (if (digit? c)
            (if (< long 800) (do (big-times b 10 (- c '0')) (go (+ p 1) (- e dot) dot (+ long 1)))
              ;; A binary64 midpoint has at most 768 significant decimal digits.
              ;; Beyond 800, only whether a discarded digit is nonzero can break a tie.
              (do (if (!= c '0') (big-set b 0 (| (big-word b 0) 1)))
                  (go (+ p 1) (+ e (- 1 dot)) dot long)))
          (and (= c '.') (not dot)) (go (+ p 1) e 1 long)
          (let (x (decimal-power p q c)) (if (= x NO-POWER) (val 0) (signed-num neg (big-float b 0 (tens (+ e x)))))))))))
(closed (decimal-in p q neg) val
  (rec go (p p n 0 e 0 dot 0 seen 0)
    (let (c (if (< p q) (load1 p 0) 0))
      (if (digit? c)
          (let (d (- c '0'))
            (if (or (u< n 922337203685477580) (and (= n 922337203685477580) (< d (+ 8 neg))))
              (go (+ p 1) (+ (* n 10) d) (- e dot) dot 1)
              (decimal-rest p q neg n e dot)))
        (and (= c '.') (not dot)) (go (+ p 1) n e 1 seen)
        (not seen) (val 0)
        (and (= p q) (not dot)) (whole-read (if neg (- 0 n) n))
        (let (x (decimal-power p q c)) (if (= x NO-POWER) (val 0) (decimal-float n (+ e x) neg)))))))
(def (tens e) (max -1200 (min 309 e)))

;; |x| * 10^p, rounded to a whole number
(closed (decimals b (x num) p)
  (let (w (& (int x) HIGHEST) e (>> w 52) m (& w (- (<< 1 52) 1)))
    (do (big-start b (if e (+ m (<< 1 52)) m)) (big-scaled b (- (max e 1) 1075) p))))
;; its digits, ending before `end`; gives where they start
(closed (big-digits b end)
  (rec go (p end)
    (if (and (= (load8 b 0) 0) (!= p end)) p
      (do (store1 p -1 (+ '0' (big-over b 10))) (go (- p 1))))))

;; A number of up to seven digits and its sign have room in a word. Halves, pairs and digits are parted all at once, the first one lowest; then the zeros in front go.
(closed (int-text n) val
  (let (neg (< n 0) m (if neg (- 0 n) n))
    (if (u< m 10000000)
      (let (q (/ m 10000) x (+ q (<< (- m (* q 10000)) 32)) q (& (>> (* x 10486) 20) 0x7f0000007f) x (+ q (<< (- x (* q 100)) 16))
            q (& (>> (* x 103) 10) 0xf000f000f000f) x (+ q (<< (- x (* q 10)) 8))
            none (& (ctz (| x (<< 1 56))) -8) w (>> (+ x 0x3030303030303030) none) k (- 8 (>> none 3)))
        (if neg (word-text (+ (<< w 8) '-') (+ k 1)) (= k 1) (letter w) (word-text w k)))
      (wide-text n))))
(def (word-text w k) val (let (s (str-room k)) (do (store8 s BYTES w) s)))
(rare (wide-text n) val
  (let (b (fresh 24) neg (< n 0) at (rec go (n (if neg n (- 0 n)) p (+ b 24)) (let (p (- p 1)) (do (store1 p 0 (- '0' (% n 10))) (if (> n -10) p (go (/ n 10) p)))))
        at (if neg (do (store1 at -1 '-') (- at 1)) at))
    (str-of at (- (+ b 24) at))))
(def (odd-num (x num)) (= (& (>> (int x) 52) 0x7ff) 0x7ff))
(rare (odd-text (x num) out) (let (t (if (not (f= x x)) (if (< (int x) 0) "-nan" "nan") (< (int x) 0) "-inf" "inf")) (do (copy out (+ t 8) (load8 t 0)) (load8 t 0))))
;; Writes the N digits at D, the first one worth 10^g, from the ones on or before, up to that worth 10^last; gives the end.
(closed (digits-text d n g last o)
  (rec go (q (max g 0) o o)
    (let (k (- g q))
      (do (store1 o 0 (if (u< k n) (load1 (+ d k) 0) '0'))
        (if (= q last) (+ o 1)
          (= q 0) (do (store1 o 1 '.') (go -1 (+ o 2)))
          (go (- q 1) (+ o 1)))))))
(def (sign-text (x num) o) (if (< (int x) 0) (do (store1 o 0 '-') (+ o 1)) o))
;; writes x with p digits behind the point; gives the length. `out` has room for 400 + p
(closed (fixed-text (x num) p out)
  (if (odd-num x) (odd-text x out)
    (let (b (fresh BIG) end (+ (fresh 2000) 2000) from (do (decimals b x p) (big-digits b end)) n (- end from))
      (- (digits-text from n (- n 1 p) (- 0 p) (sign-text x out)) out))))
;; the first p digits of x to those before `end`, and the power of ten of the first one
(closed (digits-of (x num) p end)
  (if (f= x 0.0) (rec go (i p) (if i (do (store1 (- end i) 0 '0') (go (- i 1))) 0))
    (let (b (fresh BIG) w (& (int x) HIGHEST) e (- (>> w 52) 1023) e (if (= e -1023) (- (bits-of w) 1075) e))
      (rec go (g (- (/ (* e 30103) 100000) 1))
        (do (decimals b x (- p 1 g))
          (if (> (- end (big-digits b end)) p) (go (+ g 1)) g))))))
;; like C's %.{p}g; ALT: with a point and all P digits
(def (pointed o yes) (if yes (do (store1 o 0 '.') (+ o 1)) o))
(closed (short-text (x num) p alt out)
  (if (odd-num x) (odd-text x out)
    (let (p (max p 1) end (+ (fresh 2000) 2000) g (digits-of x p end) d (- end p) o (sign-text x out)
          n (rec go (n p) (if (and (> n 1) (not alt) (= (load1 (+ d n) -1) '0')) (go (- n 1)) n)))
      (- (if (or (< g -4) (>= g p)) (power-text g (pointed (digits-text d n 0 (- 1 n) o) (and alt (= n 1)))) (pointed (digits-text d n g (min 0 (- (+ g 1) n)) o) (and alt (= (+ g 1) n)))) out))))
;; e+xx; gives the end
(closed (power-text g q)
  (let (a (if (< g 0) (- 0 g) g) q (do (store1 q 0 'e') (store1 q 1 (if (< g 0) '-' '+')) (if (>= a 100) (do (store1 q 2 (+ '0' (/ a 100))) (+ q 3)) (+ q 2))))
    (do (store1 q 0 (+ '0' (% (/ a 10) 10))) (store1 q 1 (+ '0' (% a 10))) (+ q 2))))
(closed (num-text (x num)) val
  (let (out (fresh 64) n (short-text x 14 0 out)
        plain (rec go (i 0) (if (= i n) 1 (let (c (load1 (+ out i) 0)) (if (or (digit? c) (= c '-')) (go (+ i 1)) 0)))))
    (if plain (do (store1 (+ out n) 0 '.') (store1 (+ out n) 1 '0') (str-of out (+ n 2))) (str-of out n))))
