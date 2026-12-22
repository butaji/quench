; js-lib-math.qc: the Math object on js.qc's object model, over the shared core (lib/math.qc m-*, lib/f64.qc).
; Every function is a row (NAME LENGTH RUN); unary functions share one adapter (math-unary).

; domain limits: binary16 has 10 fraction bits and its least normal exponent is -14
(define F16-QE-OFFSET 42)          ; the binary16 quantum exponent is the double's exponent less 10 (+52 - 10)
(define F16-MIN-QE -24)            ; the least binary16 subnormal is 2^-24
(define F16-MAX 65504.0)           ; the largest finite binary16
(define RNG-SHIFT 11)              ; the generator keeps its top 53 bits
(define UINT32-BITS 32)

(define (install-math g)
  (let ((M (plain-object)))
    (begin
      (def-data g (quote Math) M 5)
      (def-data M SYM-TOSTRINGTAG "Math" 4)
      (def-consts M (math-constants))
      (def-rows M (map unary-row (math-unary-table)))
      (def-rows M (math-multi-rows))
      M)))

; Math constant rows: (NAME VALUE), not writable, enumerable or configurable
(define (math-constants)
  (list (list "E" 2.718281828459045) (list "LN10" 2.302585092994046) (list "LN2" 0.6931471805599453)
        (list "LOG10E" 0.4342944819032518) (list "LOG2E" 1.4426950408889634) (list "PI" 3.141592653589793)
        (list "SQRT1_2" 0.7071067811865476) (list "SQRT2" 1.4142135623730951)))

; the one-argument functions: (NAME F) with F taking and returning floats
(define (math-unary-table)
  (list (list "abs" (fn (x) (fabs x))) (list "acos" (fn (x) (m-acos x))) (list "acosh" (fn (x) (m-acosh x)))
        (list "asin" (fn (x) (m-asin x))) (list "asinh" (fn (x) (m-asinh x))) (list "atan" (fn (x) (m-atan x)))
        (list "atanh" (fn (x) (m-atanh x))) (list "cbrt" (fn (x) (m-cbrt x))) (list "ceil" (zero-keeping fceil))
        (list "cos" (fn (x) (m-cos x))) (list "cosh" (fn (x) (m-cosh x))) (list "exp" (fn (x) (m-exp x)))
        (list "expm1" (fn (x) (m-expm1 x))) (list "floor" (zero-keeping ffloor)) (list "fround" (fn (x) (%f32 x)))
        (list "f16round" math-f16round) (list "log" (fn (x) (m-log x))) (list "log1p" (fn (x) (m-log1p x)))
        (list "log10" (fn (x) (m-log10 x))) (list "log2" (fn (x) (m-log2 x))) (list "round" math-round)
        (list "sign" math-sign) (list "sin" (fn (x) (m-sin x))) (list "sinh" (fn (x) (m-sinh x)))
        (list "sqrt" (fn (x) (%fsqrt x))) (list "tan" (fn (x) (m-tan x))) (list "tanh" (fn (x) (m-tanh x)))
        (list "trunc" (zero-keeping ftrunc))))
; -0 maps to itself (the core's floor, ceil and trunc give +0 for it)
(define (zero-keeping f) (fn (x) (if (fneg0? x) x (f x))))
(define (unary-row r) (list (%car r) 1 (math-unary (%car (%cdr r)))))
(define (math-unary f) (fn (this args nt) (math-num (f (math-arg args 0)))))

; the functions of two or more arguments, and random
(define (math-multi-rows)
  (list (list "atan2" 2 (fn (this args nt) (math-num (m-atan2 (math-arg args 0) (math-arg args 1)))))
        (list "pow" 2 (fn (this args nt) (math-num (math-pow (math-arg args 0) (math-arg args 1)))))
        (list "imul" 2 (fn (this args nt) (wrap32 (%mul (to-int32 (arg args 0)) (to-int32 (arg args 1))))))
        (list "clz32" 1 (fn (this args nt) (- UINT32-BITS (int-bits (to-uint32 (arg args 0))))))
        (list "max" 2 (fn (this args nt) (math-num (math-fold math-max-step NINF (math-args args)))))
        (list "min" 2 (fn (this args nt) (math-num (math-fold math-min-step POSINF (math-args args)))))
        (list "hypot" 2 (fn (this args nt) (math-num (math-hypot (math-args args)))))
        (list "sumPrecise" 1 (fn (this args nt) (math-num (sum-precise (iterable-values (arg args 0))))))
        (math-random-row)))

; ---- argument and result shapes ----
; a JS argument as a float (ToNumber first)
(define (math-arg args i) (tofloat (to-number (arg args i))))
(define (math-args args) (map (fn (v) (tofloat (to-number v))) args))
; a float result as a JS number (integral values become ints, -0 stays)
(define (math-num f) (num-norm-mul f))

; ---- exact special rules ----
(define (math-sign x) (cond ((fnan? x) x) ((%feq x 0.0) x) ((%flt 0.0 x) (math-num 1.0)) (else (math-num -1.0))))
; halves go up; a result of zero from a negative argument is -0
(define (math-round x)
  (if (fneg0? x) x
      (let* ((f (ffloor x)) (r (if (%flt (%fsub x f) 0.5) f (%fadd f 1.0))))
        (if (if (%feq r 0.0) (%flt x 0.0) #f) FNEG0 r))))
; the Number::exponentiate rules that differ from C's pow
(define (math-pow x y)
  (cond ((fnan? y) NOTNUM)
        ((%feq y 0.0) 1.0)
        ((fnan? x) NOTNUM)
        ((if (%feq (fabs x) 1.0) (finf? y) #f) NOTNUM)
        (else (m-pow x y))))
; the left fold of step over xs from init, the step keeping NaN and the signed zeros
(define (math-fold step init xs) (if (%null? xs) init (math-fold step (step init (%car xs)) (%cdr xs))))
(define (math-max-step acc x)
  (cond ((fnan? acc) acc) ((fnan? x) x) ((%flt acc x) x) ((%flt x acc) acc) ((neg-zero? acc) x) (else acc)))
(define (math-min-step acc x)
  (cond ((fnan? acc) acc) ((fnan? x) x) ((%flt x acc) x) ((%flt acc x) acc) ((neg-zero? x) x) (else acc)))
(define (math-any? p xs) (if (%null? xs) #f (if (p (%car xs)) #t (math-any? p (%cdr xs)))))
; the length of the hypotenuse of xs: infinite beats NaN, all zeros give +0, else scaled by the largest magnitude
(define (math-hypot xs)
  (cond ((math-any? finf? xs) POSINF)
        ((math-any? fnan? xs) NOTNUM)
        (else (let ((m (math-fold math-max-step 0.0 (map fabs xs))))
                (if (%feq m 0.0) 0.0 (%fmul m (%fsqrt (math-sumsq xs m 0.0))))))))
(define (math-sumsq xs m acc)
  (if (%null? xs) acc (let ((q (%fdiv (%car xs) m))) (math-sumsq (%cdr xs) m (%fadd acc (%fmul q q))))))

; binary16: round to 11 significant bits (10 below the normal range), ties to even, overflow past 65504
(define (math-f16round x)
  (if (if (fnan? x) #t (if (finf? x) #t (%feq x 0.0))) x
      (let* ((ax (fabs x)) (qe (f16-quantum ax)) (v (fscale (f16-int (fscale ax (- 0 qe))) qe)))
        (cond ((%flt F16-MAX v) (if (%flt x 0.0) NINF POSINF))
              ((%flt x 0.0) (fneg v))
              (else v)))))
; the exponent of the binary16 quantum for |x| (the exponent of x less 10, at least -24)
(define (f16-quantum ax) (let ((qe (+ (%cdr (fdecompose ax)) F16-QE-OFFSET))) (if (< qe F16-MIN-QE) F16-MIN-QE qe)))
; the nearest integer to y >= 0, ties to even
(define (f16-int y)
  (let* ((n (ffloor y)) (fr (%fsub y n)))
    (if (if (%flt 0.5 fr) #t (if (%feq fr 0.5) (%eq? (%and (%f2i n) 1) 1) #f)) (%fadd n 1.0) n)))

; Math.random: a 64-bit linear congruential generator, its state in a block; the top 53 bits give the float
(define RNG-SEED 88172645463325252) (define RNG-MUL 6364136223846793005) (define RNG-INC 1442695040888963407)
(define RNG-MASK 9007199254740991)
(define (math-random-row)
  (let ((st (%alloc 1)))
    (begin (%store st 0 RNG-SEED)
           (list "random" 0 (fn (this args nt) (math-num (rng-next st)))))))
(define (rng-next st)
  (let ((s (%add (%mul (%load st 0) RNG-MUL) RNG-INC)))
    (begin (%store st 0 s) (%fdiv (%i2f (%and (%shr s RNG-SHIFT) RNG-MASK)) F2-53))))

; ---- Math.sumPrecise: the exact sum of the numbers, rounded once (the sum of |x| 2^1074 for each sign) ----
; the values must all be Numbers; NaN, both infinities, all -0 (or none) are special, an exact zero is +0
(define (iterable-values v) (if (if (obj? v) #t (str? v)) (iterate-list v) (throw-type (quote not-iterable))))
(define (sum-precise vs)
  (if (math-any? (fn (v) (not (num? v))) vs) (throw-type (quote sumPrecise-non-number))
      (sum-floats (map tofloat vs))))
(define (sum-floats xs)
  (cond ((math-any? fnan? xs) NOTNUM)
        ((if (math-any? is-pinf? xs) (math-any? is-ninf? xs) #f) NOTNUM)
        ((math-any? is-pinf? xs) POSINF)
        ((math-any? is-ninf? xs) NINF)
        ((all? fneg0? xs) FNEG0)
        (else (sum-exact xs))))
(define (is-pinf? x) (%feq x POSINF))
(define (is-ninf? x) (%feq x NINF))
; the exact sum of finite xs, rounded to a double
(define (sum-exact xs)
  (let* ((P (sum-scaled xs (fn (x) (%flt 0.0 x)) ())) (N (sum-scaled xs (fn (x) (%flt x 0.0)) ())) (c (big-cmp P N)))
    (cond ((= c 0) 0.0)
          ((> c 0) (big-to-double (big-sub P N)))
          (else (fneg (big-to-double (big-sub N P)))))))
; the sum of |x| 2^1074 over the xs with sign-ok? (nonzero, finite), as a bignum
(define (sum-scaled xs sign-ok? acc)
  (if (%null? xs) acc
      (let ((x (%car xs)))
        (sum-scaled (%cdr xs) sign-ok? (if (sign-ok? x) (big-add acc (big-scaled (fabs x))) acc)))))
(define (big-scaled ax)
  (let ((me (fdecompose ax))) (big-shl (big-of-int (%car me)) (- (%cdr me) MIN-SUBNORMAL-EXP))))
; a bignum B as the double B 2^-1074, rounded once (ties to even)
(define (big-to-double b)
  (let ((k (- (big-bits b) F64-SIGNIFICAND-BITS)))
    (if (<= k 0) (fscale (%i2f (big-to-int b)) MIN-SUBNORMAL-EXP)
        (let* ((qr (big-divmod b (big-shl (quote (1)) k))) (q (%car qr)) (r (%cdr qr)))
          (fscale (%i2f (big-to-int (if (big-round-up? q r k) (big-add q (quote (1))) q))) (+ k MIN-SUBNORMAL-EXP))))))
; the discarded part r of q 2^k is past half, or exactly half with an odd q
(define (big-round-up? q r k)
  (let ((c (big-cmp (big-shl r 1) (big-shl (quote (1)) k))))
    (if (= c 0) (= (%and (big-limb q) 1) 1) (> c 0))))
