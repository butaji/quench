; f64.qc: the IEEE-754 double as exact integers, on the kernel's float ops alone (no bit casts). The
; shared builtin core (qc/kernel/lib) is written on it: number text, parsing and math.
;   (fnan? x) (finf? x) (fneg0? x)      the special values
;   (fabs x) (fneg x)                    sign
;   (fpow2 k)                            2^k exactly, for -1074 <= k <= 1023
;   (fscale x k)                         x * 2^k, rounded once (ldexp)
;   (fdecompose x)                       finite nonzero |x| as (m . e), |x| = m * 2^e, m < 2^53, e >= -1074;
;                                        m >= 2^52 unless x is subnormal (then e = -1074)
;   (ftrunc x) (ffloor x) (fceil x)      the integral float toward zero, down, up; -0.0 and NaN kept
(define FINF (%fdiv 1.0 0.0)) (define FNEG0 (%fmul -1.0 0.0))
(define (fnan? x) (if (%feq x x) #f #t))
(define (finf? x) (if (%feq x FINF) #t (%feq x (%fsub 0.0 FINF))))
(define (fneg0? x) (if (%feq x 0.0) (%flt (%fdiv 1.0 x) 0.0) #f))
(define (fneg x) (%fmul -1.0 x))
(define (fabs x) (if (%flt x 0.0) (fneg x) (if (fneg0? x) 0.0 x)))
(define (fpow2-pos k acc b)
  (if (%eq? k 0) acc (fpow2-pos (%shr k 1) (if (%eq? (%and k 1) 1) (%fmul acc b) acc) (%fmul b b))))
(define (fpow2 k)
  (cond ((%lt k -1022) (%fmul (fpow2 -1022) (fpow2 (%add k 1022))))
        ((%lt k 0) (%fdiv 1.0 (fpow2-pos (%neg k) 1.0 2.0)))
        (else (fpow2-pos k 1.0 2.0))))
; musl's scalbn: the steps keep every product but the last exact, so the result rounds once
(define (fscale x k)
  (cond ((%lt 1023 k)
         (let ((y (%fmul x (fpow2 1023))) (n (%sub k 1023)))
           (if (%lt 1023 n) (%fmul (%fmul y (fpow2 1023)) (fpow2 (if (%lt 1023 (%sub n 1023)) 1023 (%sub n 1023))))
               (%fmul y (fpow2 n)))))
        ((%lt k -1022)
         (let ((y (%fmul x (fpow2 -969))) (n (%add k 969)))
           (if (%lt n -1022)
               (let ((z (%fmul y (fpow2 -969))) (m (%add n 969)))
                 (%fmul z (fpow2 (if (%lt m -1022) -1022 m))))
               (%fmul y (fpow2 n)))))
        (else (%fmul x (fpow2 k)))))
(define F2-52 4503599627370496.0) (define F2-53 9007199254740992.0)
; a in [2^52, 2^53) by exact power-of-two steps, counting the exponent
(define (fnorm-down a e) (if (%flt a F2-53) (fnorm-up a e) (fnorm-down (%fmul a 0.5) (%add e 1))))
(define (fnorm-up a e) (if (%flt a F2-52) (fnorm-up (%fmul a 2.0) (%sub e 1)) (%cons (%f2i a) e)))
(define (fnorm-big a e) (if (%flt a 1.0e300) (fnorm-down a e) (fnorm-big (%fmul a (fpow2 -900)) (%add e 900))))
(define (fnorm-small a e) (if (%flt a 1.0e-300) (fnorm-small (%fmul a (fpow2 900)) (%sub e 900)) (fnorm-big a e)))
(define (fdecompose x)
  (let ((me (fnorm-small (fabs x) 0)))
    (let ((m (%car me)) (e (%sub (%cdr me) 0)))
      (if (%lt e -1074) (%cons (%shr m (%sub -1074 e)) -1074) me))))
(define (fintegral? x) (if (%flt (fabs x) F2-52) #f #t))
(define (ftrunc x)
  (if (if (fnan? x) #t (fintegral? x)) x
      (let ((t (%i2f (%f2i x)))) (if (if (%feq t 0.0) (%flt x 0.0) #f) FNEG0 t))))
(define (ffloor x)
  (let ((t (ftrunc x))) (if (%flt x t) (%fsub t 1.0) t)))
(define (fceil x)
  (let ((t (ftrunc x))) (if (%flt t x) (let ((u (%fadd t 1.0))) (if (%feq u 0.0) FNEG0 u)) t)))
