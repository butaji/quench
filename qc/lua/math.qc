;; THE LIBRARY'S NUMBERS.
(def (lib-sqrt (f val) (x val)) val
  (num-val (fsqrt (if (float? x) (num-of x) (need-number 1 "sqrt" x)))))
(def (lib-abs (f val) (x val)) val
  (if (whole? x) (let (n (int-of x)) (if (< n 0) (int-val (- 0 n)) (int-val n)))
    (num-val (magnitude (if (float? x) (num-of x) (need-number 1 "abs" x))))))
(def (lib-floor (f val) (x val)) val
  (if (int? x) x (boxed? x) x
    (let (y (num-val (floor (if (float? x) (num-of x) (need-number 1 "floor" x)))) w (whole-of y)) (if (= w 0) y w))))
(def (lib-ceil (f val) (x val)) val
  (if (int? x) x (boxed? x) x
    (let (y (num-val (upwards (if (float? x) (num-of x) (need-number 1 "ceil" x)))) w (whole-of y)) (if (= w 0) y w))))
(def (upwards (x num)) num (fneg (floor (fneg x))))
;; the first of all that no other one goes before, or that goes before no other one
(closed (furthest (l val) name most) val
  (rec go (i 1 m (number-needed 1 name (has-given l 0 name)))
    (if (< i (list-count l)) (let (v (number-needed (+ i 1) name (list-at l i))) (go (+ i 1) (if (if most (lua-lt m v) (lua-lt v m)) v m))) m)))
(closed (lib-max (f val) (l val)) val (furthest l "max" 1))
(closed (lib-min (f val) (l val)) val (furthest l "min" 0))
;; x = n * pi/2 + r + e, pi/2 in three parts: enough for x up to 2^50; then the series of the sine or cosine of r, |r| < pi/4
(def (lib-sin (f val) (x val)) val (num-val (turned (if (float? x) (num-of x) (need-number 1 "sin" x)) 0)))
(def (lib-cos (f val) (x val)) val (num-val (turned (if (float? x) (num-of x) (need-number 1 "cos" x)) 1)))
(closed (turned (x num) quarter) num
  (if (odd-num x) F-NAN
    (let (n (floor (f+ (f* x (num 0x3fe45f306dc9c883)) 0.5)) high (num 0x3ff921fb54442d18) low (num 0x3c91a62633145c07) p (f* n high) pl (fneg (product-rest n high p)) w (fneg (f* n low))
          a (f- x p) b (f+ a pl) r (f+ b w) e (f- (f+ (sum-rest a pl b) (sum-rest b w r)) (f+ (product-rest n low (fneg w)) (f* n (num 0xb91f1976b7ed8fbc)))) q (+ (trunc n) quarter) z (f* r r)
          y (if (& q 1)
              (f+ (f- 1.0 (f* z 0.5)) (f- (f* (f* z z) (f+ (num 0x3fa555555555554c) (f* z (f+ (num 0xbf56c16c16c15177) (f* z (f+ (num 0x3efa01a019cb1590)
                (f* z (f+ (num 0xbe927e4f809c52ad) (f* z (f+ (num 0x3e21ee9ebdb4b1c4) (f* z (num 0xbda8fae9be8838d4)))))))))))) (f* r e)))
              (f+ r (f+ e (f* (f* z r) (f+ (num 0xbfc5555555555549) (f* z (f+ (num 0x3f8111111110f8a6) (f* z (f+ (num 0xbf2a01a019c161d5)
                (f* z (f+ (num 0x3ec71de357b1fe7d) (f* z (f+ (num 0xbe5ae5e68a2b9ceb) (f* z (num 0x3de5d93a5acfd57c))))))))))))))))
      (if (& q 2) (f- 0.0 y) y))))

(apart (lib-tan (f val) (x val)) val (let (x (need-number 1 "tan" x)) (num-val (f/ (turned x 0) (turned x 1)))))
;; |x| is brought near 0 by the difference to an angle whose tangent is known: 1/2, 1, 3/2 or infinity; behind it stands what that angle lacks.
(closed (arc-tangent (x num)) num
  (let (a (magnitude x))
    (if (f< a 0.4375) (f- x (arc-rest x))
      (fneg-if (< (int x) 0)
        (if (f< a 0.6875) (arc-from (num 0x3fddac670561bb4f) (num 0x3c7a2b7f222f65e2) (f/ (f- (f+ a a) 1.0) (f+ 2.0 a)))
          (f< a 1.1875) (arc-from (num 0x3fe921fb54442d18) (num 0x3c81a62633145c07) (f/ (f- a 1.0) (f+ a 1.0)))
          (f< a 2.4375) (arc-from (num 0x3fef730bd281f69b) (num 0x3c7007887af0cbbd) (f/ (f- a 1.5) (f+ 1.0 (f* 1.5 a))))
          (arc-from (num 0x3ff921fb54442d18) (num 0x3c91a62633145c07) (f/ -1.0 a)))))))
(def (fneg-if yes (x num)) num (if yes (fneg x) x))
(def (arc-from (high num) (low num) (x num)) num (f- high (f- (f- (arc-rest x) low) x)))
(closed (arc-rest (x num)) num
  (let (z (f* x x) w (f* z z))
    (f* x (f+ (f* z (f+ (num 0x3fd555555555550d) (f* w (f+ (num 0x3fc24924920083ff) (f* w (f+ (num 0x3fb745cdc54c206e) (f* w (f+ (num 0x3fb10d66a0d03d51) (f* w (f+ (num 0x3fa97b4b24760deb) (f* w (num 0x3f90ad3ae322da11))))))))))))
              (f* w (f+ (num 0xbfc999999998ebc4) (f* w (f+ (num 0xbfbc71c6fe231671) (f* w (f+ (num 0xbfb3b0f2af749a6d) (f* w (f+ (num 0xbfadde2d52defd9a) (f* w (num 0xbfa2b4442c6a6c2f))))))))))))))
(closed (angle-of (y num) (x num)) num
  (if (or (not (f= x x)) (not (f= y y))) (num F-NAN)
    (let (a (magnitude y) b (magnitude x) t (if (and (f= a b) (or (f= a 0.0) (odd-num a))) (if (f= a 0.0) 0.0 (arc-tangent 1.0)) (arc-tangent (f/ a b))))
      (fneg-if (< (int y) 0) (if (< (int x) 0) (f- (num 0x400921fb54442d18) (f- t (num 0x3ca1a62633145c07))) t)))))
(apart (lib-atan (f val) (y val) (x val)) val (num-val (let (y (need-number 1 "atan" y)) (if (= x 0) (arc-tangent y) (angle-of y (need-number 2 "atan" x))))))
(def (other-leg (x num)) num (fsqrt (f* (f- 1.0 x) (f+ 1.0 x))))
(apart (lib-asin (f val) (x val)) val (let (x (need-number 1 "asin" x)) (num-val (angle-of x (other-leg x)))))
(apart (lib-acos (f val) (x val)) val (let (x (need-number 1 "acos" x)) (num-val (angle-of (other-leg x) x))))
(apart (lib-exp (f val) (x val)) val (num-val (exp-of (need-number 1 "exp" x))))
(apart (lib-log (f val) (x val) (base val)) val
  (let (x (need-number 1 "log" x))
    (num-val
      (if (f< x 0.0) (num F-NAN) (f= x 0.0) (if (= base 0) (num 0xfff0000000000000) (f/ (num 0xfff0000000000000) (log-of (need-number 2 "log" base))))
        (let (l (log-of x) rest (num (load8 LOG-REST 0)) b (if (= base 0) 0.0 (need-number 2 "log" base)))
          (if (= base 0) l (f= b 2.0) (times-long l rest (num 0x3ff71547652b82fe) (num 0x3c7777d0ffda0d24)) (f= b 10.0) (times-long l rest (num 0x3fdbcb7b1526e50e) (num 0x3c695355baaafad3))
            (f/ l (log-of b))))))))
;; The product of two that are each carried in two floats.
(def (times-long (a num) (al num) (b num) (bl num)) num (if (odd-num a) a (let (p (f* a b)) (f+ p (f+ (product-rest a b p) (f+ (f* a bl) (f* al b)))))))
(def (lib-deg (f val) (x val)) val (num-val (f* (if (float? x) (num-of x) (need-number 1 "deg" x)) (num 0x404ca5dc1a63c1f8))))
(def (lib-rad (f val) (x val)) val (num-val (f* (if (float? x) (num-of x) (need-number 1 "rad" x)) (num 0x3f91df46a2529d39))))
(apart (lib-fmod (f val) (a val) (b val)) val
  (let (a (number-needed 1 "fmod" a) b (number-needed 2 "fmod" b))
    (if (and (whole? a) (whole? b)) (let (n (int-of a) by (int-of b)) (if (= by 0) (wrong-argument 2 "fmod" (str-text "zero")) (int-val (if (= by -1) 0 (% n by)))))
      (num-val (rest-of (to-num a) (to-num b))))))
(apart (lib-modf (f val) (x val)) val
  (let (v (number-needed 1 "modf" x))
    (if (whole? v) (list-2 v (num-val 0.0))
      (let (x (num-of v) n (if (f< x 0.0) (upwards x) (floor x))) (list-2 (let (w (whole-of (num-val n))) (if (= w 0) (num-val n) w)) (num-val (if (f= x n) 0.0 (f- x n))))))))
(apart (lib-tointeger (f val) (l val)) val (whole-of (as-number (has-given l 0 "tointeger"))))
(apart (lib-math-type (f val) (l val)) val (let (x (has-given l 0 "type")) (if (whole? x) (str-text "integer") (float? x) (str-text "float") (val 0))))
(apart (lib-ult (f val) (a val) (b val)) val (lua-bool (u< (need-int 1 "ult" a) (need-int 2 "ult" b))))

;; RANDOM NUMBERS as Lua 5.4 makes them (xoshiro256**), so the same seed gives the same ones. All zero: nobody has asked yet.
(room CHANCE 32)
(def (turned-left x n) (| (<< x n) (>> x (- 64 n))))
(closed (seeded a b) (do (store8 CHANCE 0 a) (store8 CHANCE 8 255) (store8 CHANCE 16 b) (store8 CHANCE 24 0) (rec go (i 0) (if (< i 16) (do (chance) (go (+ i 1)))))))
(closed (chance)
  (let (s0 (load8 CHANCE 0) s1 (load8 CHANCE 8) s2 (^ (load8 CHANCE 16) s0) s3 (^ (load8 CHANCE 24) s1))
    (do (store8 CHANCE 8 (^ s1 s2)) (store8 CHANCE 0 (^ s0 s3)) (store8 CHANCE 16 (^ s2 (<< s1 17))) (store8 CHANCE 24 (turned-left s3 45))
        (* (turned-left (* s1 5) 7) 9))))
(def (seeded-now) (let (t (fresh 16)) (do (sys 228 1 t) (seeded-with (^ (load8 t 8) (<< (load8 t 0) 30)) (^ (load8 t 0) (<< (load8 t 8) 20))))))
;; Gives the two halves of the seed: with them the same numbers come again.
(def (seeded-with a b) val (do (seeded a b) (let (x (int-val a) y (at-hand x)) (list-2 y (int-val b)))))
(apart (lib-random (f val) (a val) (b val) (more val)) val
  (do
    (only-at-run)
    (if (!= more 0) (int (fails "wrong number of arguments")))
    (if (= (load8 CHANCE 8) 0) (if (= (| (load8 CHANCE 0) (load8 CHANCE 16) (load8 CHANCE 24)) 0) (seeded-now)))
    (let (x (chance))
      (if (= a 0) (num-val (f* (float (>> x 11)) (num 0x3ca0000000000000)))
        (let (low (if (= b 0) 1 (need-int 1 "random" a)) up (if (= b 0) (need-int 1 "random" a) (need-int 2 "random" b)))
          (if (and (= b 0) (= up 0)) (int-val x)
            (< up low) (wrong-argument 1 "random" (str-text "interval is empty"))
            (let (n (- up low) mask (rec go (m n k 1) (if (> k 32) m (go (| m (>> m k)) (* 2 k)))))
              (int-val (+ low (rec go (x x) (let (x (& x mask)) (if (u< n x) (go (chance)) x))))))))))))
(apart (lib-randomseed (f val) (a val) (b val)) val
  (do
    (only-at-run)
    (if (= a 0) (seeded-now)
      (seeded-with (need-int 1 "randomseed" a) (int-or 2 "randomseed" b 0)))))
