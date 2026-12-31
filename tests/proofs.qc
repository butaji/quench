;; Each body receives arbitrary words. Main gives its residual row budget.
(def (commute x y z) (- (* x y) (* y x)))
(def (cross x y z) (- (+ x y) (+ y z)))
(def (difference x y z) (- (- x z) (- y z)))
(def (telescoping x y z) (+ (- x y) (- y z)))
(def (xor-bijection x y z) (= (^ x z) (^ y z)))
(def (odd-scale x y z) (= (* x 3) (* y 3)))
(def (factor x y z) (+ (* x 7) x))
(def (self-divide x y z) (/ (| x 1) (| x 1)))
(def (zero-dividend x y z) (/ 0 (| x 1)))
(def (negative-mod x y z) (% x -1))
(def (unsigned-bias x y z) (u< (^ x -9223372036854775808) (^ y -9223372036854775808)))
(def (mask-join x y z) (| (& x 255) (& x -256)))
(def (bit-toggle x y z) (^ (| x 15) 15))
(def (mask-disjoint x y z) (& (& x 170) (& y 85)))
(def (shift-mask x y z) (>> (& x -256) 8))
(def (truncate x y z) (<< (& x 255) 56))
(def (shift-bound x y z) (< (>> x 8) 256))
(def (order-dual x y z) (if (< x y) 5 (if (< y x) 7 (if (= x y) 11 13))))
(def (trichotomy x y z) (if (< x y) 5 (if (= x y) 7 (if (< y x) 11 13))))
(def (bool-product x y z) (* (< x y) (< x y)))
(def (floor-idempotent x y z) (int (floor (floor (num x)))))
(def (floor-int x y z) (int (floor (float x))))
(def (float-eq x y z) (f= (float (& x 255)) (float (& y 255))))
(def (float-order x y z) (f< (float x) (float y)))
(def (nan-free x y z) (f= (float x) (float x)))
(def (nonzero-mul x y z) (= (* x 3) 0))
(def (upper-product x y z) (mulh (& x 65535) (& y 65535)))
(def (float-exact-order x y z) (f< (float (& x 65535)) (float (& y 65535))))
(def (even-scale x y z) (= (* x 2) (* y 2)))
(def (rounded-equality x y z) (f= (float x) (float y)))
(def (signed-wrap x y z) (< (+ x z) (+ y z)))
(def (partial-mask x y z) (>> (& x -257) 8))
(def (nonmatching-bit x y z) (^ (| x 15) 7))
(def (boundary-shift x y z) (< (>> x 63) 2))
(def (unsigned-path x y z) (if (u< x y) 5 (if (= x y) 7 (if (u< y x) 11 13))))
(def (unsigned-dual x y z) (if (u< x y) 5 (if (u< y x) 7 (if (= x y) 11 13))))
(def (self-remainder x y z) (% (| x 1) (| x 1)))
(def (same-origin x y z) (- (- z x) (- z y)))
(def (main n)
  (case n
    (float-order even-scale rounded-equality signed-wrap partial-mask nonmatching-bit boundary-shift) 0
    (mask-join) 1
    (commute cross difference telescoping xor-bijection odd-scale self-divide zero-dividend negative-mod unsigned-bias mask-disjoint bool-product nan-free upper-product self-remainder same-origin) 2
    (factor bit-toggle shift-mask truncate shift-bound floor-int nonzero-mul) 3
    (floor-idempotent) 4
    (float-eq float-exact-order) 5
    (order-dual trichotomy unsigned-path unsigned-dual) 14
    -1))
