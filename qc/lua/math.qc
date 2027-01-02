;; THE LIBRARY'S NUMBERS.
(def (lib-sqrt (f val) (x val)) val
  (num-val (fsqrt (if (float? x) (num-of x) (need-number 1 "sqrt" x)))))
(def (lib-abs (f val) (x val)) val
  (if (whole? x) (let (n (int-of x)) (if (< n 0) (int-val (- 0 n)) (int-val n)))
    (num-val (magnitude (if (float? x) (num-of x) (need-number 1 "abs" x))))))
(def (lib-floor (f val) (x val)) val
  (if (int? x) x (float? x) (short-form (floor (num-of x))) (and (not JS) (boxed? x)) x
    (short-form (floor (need-number 1 "floor" x)))))
(def (lib-ceil (f val) (x val)) val
  (if (int? x) x (float? x) (short-form (upwards (num-of x))) (and (not JS) (boxed? x)) x
    (short-form (upwards (need-number 1 "ceil" x)))))
(def (upwards (x num)) num (fneg (floor (fneg x))))
;; the first of all that no other one goes before, or that goes before no other one
(closed (furthest (l val) name most) val
  (rec go (i 1 m (number-needed 1 name (has-given l 0 name)))
    (if (< i (list-count l)) (let (v (number-needed (+ i 1) name (list-at l i))) (go (+ i 1) (if (if most (lua-lt m v) (lua-lt v m)) v m))) m)))
(closed (lib-max (f val) (l val)) val (furthest l "max" 1))
(closed (lib-min (f val) (l val)) val (furthest l "min" 0))
;; x = n * pi/2 + r + e, pi/2 in three parts; then the series of fdlibm for the sine, the cosine or the tangent of r, |r| < pi/4
(def (lib-sin (f val) (x val)) val (num-val (turned (if (float? x) (num-of x) (need-number 1 "sin" x)) 0)))
(def (lib-cos (f val) (x val)) val (num-val (turned (if (float? x) (num-of x) (need-number 1 "cos" x)) 1)))
(def TANGENT 2)
(closed (turned (x num) what) num
  (if (odd-num x) (num F-NAN) (f<= (magnitude x) (num 0x3fe921fb54442d18)) (if (= what TANGENT) (tangent-of x 0.0 0) what (cosine-of x 0.0) (sine-of x 0.0))
    (let (n (floor (f+ (f* x (num 0x3fe45f306dc9c883)) 0.5)) t (f- x (f* n (num 0x3ff921fb54400000))) w (f* n (num 0x3dd0b4611a600000)) s (f- t w) w (f- (f* n (num 0x3ba3198a2e037073)) (f- (f- t s) w)) r (f- s w) e (f- (f- s r) w))
      (if (= what TANGENT) (tangent-of r e (& (trunc n) 1))
        (let (q (+ (trunc n) what) y (if (& q 1) (cosine-of r e) (sine-of r e))) (if (& q 2) (f- 0.0 y) y))))))
(def (sine-of (x num) (y num)) num (let (z (f* x x) v (f* z x) r (f+ (f+ (num 0x3f8111111110f8a6) (f* z (f+ (num 0xbf2a01a019c161d5) (f* z (num 0x3ec71de357b1fe7d))))) (f* (f* z (f* z z)) (f+ (num 0xbe5ae5e68a2b9ceb) (f* z (num 0x3de5d93a5acfd57c)))))) (f- x (f- (f- (f* z (f- (f* 0.5 y) (f* v r))) y) (f* v (num 0xbfc5555555555549))))))
(def (cosine-of (x num) (y num)) num (let (z (f* x x) w (f* z z) r (f+ (f* z (f+ (num 0x3fa555555555554c) (f* z (f+ (num 0xbf56c16c16c15177) (f* z (num 0x3efa01a019cb1590)))))) (f* (f* w w) (f+ (num 0xbe927e4f809c52ad) (f* z (f+ (num 0x3e21ee9ebdb4b1c4) (f* z (num 0xbda8fae9be8838d4))))))) h (f* 0.5 z) a (f- 1.0 h)) (f+ a (f+ (f- (f- 1.0 a) h) (f- (f* z r) (f* x y))))))
;; TURN: minus one over it
(closed (tangent-of (x num) (y num) turn) num
  (if (f< (magnitude x) (num 0x3e30000000000000)) (if turn (f/ -1.0 x) x)
  (let (far (f<= (num 0x3fe5942800000000) (magnitude x)) minus (and far (f< x 0.0)) x (fneg-if minus x) y (fneg-if minus y) x (if far (f+ (f- (num 0x3fe921fb54442d18) x) (f- (num 0x3c81a62633145c07) y)) x) y (if far 0.0 y)
        z (f* x x) w (f* z z) s (f* z x) r (f+ (f+ y (f* z (f+ (f* s (f+ (f+ (num 0x3fc111111110fe7a) (f* w (f+ (num 0x3f9664f48406d637) (f* w (f+ (num 0x3f6d6d22c9560328) (f* w (f+ (num 0x3f4344d8f2f26501) (f* w (f+ (num 0x3f147e88a03792a6) (f* w (num 0xbef375cbdb605373))))))))))) (f* z (f+ (num 0x3faba1ba1bb341fe) (f* w (f+ (num 0x3f8226e3e96e8493) (f* w (f+ (num 0x3f57dbc8fee08315) (f* w (f+ (num 0x3f3026f71a8d1068) (f* w (f+ (num 0x3f12b80f32f0a7e9) (f* w (num 0x3efb2a7074bf7ad4)))))))))))))) y))) (f* (num 0x3fd5555555555563) s)) w (f+ x r))
    (if far (let (v (if turn -1.0 1.0)) (fneg-if minus (f- v (f* 2.0 (f- x (f- (f/ (f* w w) (f+ w v)) r))))))
      (not turn) w
      (let (z (head-of-num w) v (f- r (f- z x)) a (f/ -1.0 w) t (head-of-num a) s (f+ 1.0 (f* t z))) (f+ t (f* a (f+ s (f* t v)))))))))
(apart (lib-tan (f val) (x val)) val (num-val (turned (need-number 1 "tan" x) TANGENT)))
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
(def PI-BITS 0x400921fb54442d18)
(closed (angle-of (y num) (x num)) num
  (if (or (not (f= x x)) (not (f= y y))) (num F-NAN)
    (let (a (magnitude y) b (magnitude x) t (if (and (f= a b) (or (f= a 0.0) (odd-num a))) (if (f= a 0.0) 0.0 (arc-tangent 1.0)) (arc-tangent (f/ a b))))
      (fneg-if (< (int y) 0) (if (< (int x) 0) (f- (num PI-BITS) (f- t (num 0x3ca1a62633145c07))) t)))))
(apart (lib-atan (f val) (y val) (x val)) val (num-val (let (y (need-number 1 "atan" y)) (if (= x 0) (arc-tangent y) (angle-of y (need-number 2 "atan" x))))))
;; The arc of a sine or a cosine, after fdlibm too: R is what the series adds for each part of it.
(def (arc-more (t num)) num (f/ (f* t (f+ (num 0x3fc5555555555555) (f* t (f+ (num 0xbfd4d61203eb6f7d) (f* t (f+ (num 0x3fc9c1550e884455) (f* t (f+ (num 0xbfa48228b5688f3b) (f* t (f+ (num 0x3f49efe07501b288) (f* t (num 0x3f023de10dfdf709)))))))))))) (f+ 1.0 (f* t (f+ (num 0xc0033a271c8a2d4b) (f* t (f+ (num 0x40002ae59c598ac8) (f* t (f+ (num 0xbfe6066c1b8d0159) (f* t (num 0x3fb3b8c5b12e9282)))))))))))
(closed (arc-sine (x num)) num
  (let (size (magnitude x))
    (if (not (f<= size 1.0)) (num F-NAN) (f< size (num 0x3e40000000000000)) x (f< size 0.5) (let (r (arc-more (f* x x))) (f+ x (f* x r)))
      (let (t (f* (f- 1.0 size) 0.5) r (arc-more t) s (fsqrt t))
        (fneg-if (f< x 0.0)
          (if (f<= (num 0x3fef333300000000) size) (f- (num 0x3ff921fb54442d18) (f- (f* 2.0 (f+ s (f* s r))) (num 0x3c91a62633145c07)))
            (let (w (head-of-num s) c (f/ (f- t (f* w w)) (f+ s w))) (f- (num 0x3fe921fb54442d18) (f- (f- (f* (f* 2.0 s) r) (f- (num 0x3c91a62633145c07) (f* 2.0 c))) (f- (num 0x3fe921fb54442d18) (f* 2.0 w)))))))))))
(closed (arc-cosine (x num)) num
  (let (size (magnitude x))
    (if (not (f<= size 1.0)) (num F-NAN) (f= x 1.0) 0.0 (f< size 0.5) (let (r (arc-more (f* x x))) (f- (num 0x3ff921fb54442d18) (f- x (f- (num 0x3c91a62633145c07) (f* x r)))))
      (let (t (f* (f- 1.0 size) 0.5) r (arc-more t) s (fsqrt t))
        (if (f< x 0.0) (f- (num 0x400921fb54442d18) (f* 2.0 (f+ s (f- (f* r s) (num 0x3c91a62633145c07)))))
          (let (w (head-of-num s) c (f/ (f- t (f* w w)) (f+ s w))) (f* 2.0 (f+ w (f+ (f* r s) c)))))))))
(apart (lib-asin (f val) (x val)) val (num-val (arc-sine (need-number 1 "asin" x))))
(apart (lib-acos (f val) (x val)) val (num-val (arc-cosine (need-number 1 "acos" x))))
(apart (lib-exp (f val) (x val)) val (num-val (exp-of (need-number 1 "exp" x))))
(apart (lib-log (f val) (x val) (base val)) val
  (let (x (need-number 1 "log" x))
    (num-val
      (if (f< x 0.0) (num F-NAN) (f= x 0.0) (if (= base 0) (num 0xfff0000000000000) (f/ (num 0xfff0000000000000) (log-of (need-number 2 "log" base))))
        (= base 0) (log-of x)
        (let (b (need-number 2 "log" base) r (f/ (log-of x) (log-of b)) n (floor (f+ r 0.5)))
          (if (and (f< (magnitude (f- r n)) 0.000000001) (f= (power-of b n) x)) n r))))))
(def (lib-deg (f val) (x val)) val (num-val (f* (if (float? x) (num-of x) (need-number 1 "deg" x)) (num 0x404ca5dc1a63c1f8))))
(def (lib-rad (f val) (x val)) val (num-val (f* (if (float? x) (num-of x) (need-number 1 "rad" x)) (num 0x3f91df46a2529d39))))
(apart (lib-fmod (f val) (a val) (b val)) val
  (let (a (number-needed 1 "fmod" a) b (number-needed 2 "fmod" b))
    (if (and (whole? a) (whole? b)) (let (n (int-of a) by (int-of b)) (if (= by 0) (wrong-argument 2 "fmod" (str-text "zero")) (int-val (if (= by -1) 0 (% n by)))))
      (num-val (rest-of (to-num a) (to-num b))))))
(apart (lib-modf (f val) (x val)) val
  (let (v (number-needed 1 "modf" x))
    (if (whole? v) (list-2 v (num-val 0.0))
      (let (x (num-of v) n (if (f< x 0.0) (upwards x) (floor x))) (list-2 (short-form n) (num-val (if (f= x n) 0.0 (f- x n))))))))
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
(def (seeded-with a b) val (do (seeded a b) (list-2 (int-val a) (int-val b))))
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
