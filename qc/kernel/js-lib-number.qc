; js-lib-number.qc: Number, Number.prototype and the parsing functions on js.qc's object model, over the shared
; core (lib/num-text.qc for the decimal text, lib/f64.qc). Rounding here is ECMAScript's (ties go up), not half-even.

; domain limits, with their units
(define MIN-SUBNORMAL-EXP -1074)   ; the exponent of the least double, 2^-1074
(define F64-SIGNIFICAND-BITS 53)   ; bits in a double's significand
(define RADIX-MIN 2) (define RADIX-MAX 36)
(define DIGITS-MAX 100)            ; toFixed, toExponential and toPrecision digit arguments
(define FIXED-TEXT-LIMIT 1.0e21)   ; toFixed prints plain notation below this magnitude
(define EXP-NOTATION-MIN -6)       ; toPrecision prints exponent notation below 10^-6

(define (install-number g)
  (let ((N (ctor g (quote Number) 1 NUMP (fn (this args nt) (number-ctor args nt)))))
    (begin
      (def-rows NUMP (number-proto-rows))
      (def-rows N (number-static-rows))
      (def-consts N (number-consts))
      (def-data N (quote parseFloat) (native (quote parseFloat) 1 parse-float-fn) 5)
      (def-data g (quote parseFloat) (js-get N (quote parseFloat)) 5)
      (def-data g (quote parseInt) (js-get N (quote parseInt)) 5)
      N)))

(define (number-ctor args nt)
  (let ((n (if (%null? args) 0 (to-number (arg args 0)))))
    (if (%null? nt) n (let ((o (wrap-prim n))) (begin (%store o 1 (proto-from nt NUMP)) o)))))
(define (parse-float-fn this args nt) (parse-float-text (to-string (arg args 0))))

; Number.prototype rows: (NAME LENGTH RUN)
(define (number-proto-rows)
  (list (list "toString" 1 (fn (this args nt) (num-radix-text (this-number this) (arg args 0))))
        (list "toFixed" 1 (fn (this args nt) (to-fixed-text (this-number this) (arg args 0))))
        (list "toExponential" 1 (fn (this args nt) (to-exp-text (this-number this) (arg args 0))))
        (list "toPrecision" 1 (fn (this args nt) (to-prec-text (this-number this) (arg args 0))))
        (list "valueOf" 0 (fn (this args nt) (this-number this)))
        (list "toLocaleString" 0 (fn (this args nt) (value-text (this-number this))))))

; Number static function rows: (NAME LENGTH RUN)
(define (number-static-rows)
  (list (list "isNaN" 1 (fn (this args nt) (bool (nan? (arg args 0)))))
        (list "isFinite" 1 (fn (this args nt) (bool (num-finite? (arg args 0)))))
        (list "isInteger" 1 (fn (this args nt) (bool (num-integer? (arg args 0)))))
        (list "isSafeInteger" 1 (fn (this args nt) (bool (num-safe? (arg args 0)))))
        (list "parseInt" 2 (fn (this args nt) (parse-int (to-string (arg args 0)) (arg args 1))))))

; Number constant rows: (NAME VALUE); the constants are neither writable, enumerable nor configurable
(define (number-consts)
  (list (list "EPSILON" 2.220446049250313e-16) (list "MAX_VALUE" 1.7976931348623157e308)
        (list "MIN_VALUE" 5e-324) (list "MAX_SAFE_INTEGER" 9007199254740991) (list "MIN_SAFE_INTEGER" -9007199254740991)
        (list "NaN" NOTNUM) (list "POSITIVE_INFINITY" POSINF) (list "NEGATIVE_INFINITY" NINF)))
(define (def-consts o rows)
  (if (%null? rows) o (let ((r (%car rows))) (begin (def-data o (%car r) (%car (%cdr r)) 0) (def-consts o (%cdr rows))))))

; ---- the static predicates ----
(define (fin? x) (if (fnan? x) #f (if (finf? x) #f #t)))
(define (num-finite? v) (cond ((int? v) #t) ((flt? v) (fin? v)) (else #f)))
(define (num-integer? v) (cond ((int? v) #t) ((flt? v) (if (fin? v) (%feq (ftrunc v) v) #f)) (else #f)))
(define (num-safe? v) (cond ((int? v) (safe? v)) ((num-integer? v) (%flt (fabs v) F2-53)) (else #f)))

; ---- the text of values ----
; the ECMAScript text of a number value: ints by their digits, floats by the shortest round-trip digits
(define (value-text v)
  (cond ((if (int? v) (safe? v) #f) (int-text v))
        ((int? v) (num-text-js (%i2f v)))
        (else (num-text-js v))))

; ---- toString(radix): V8's DoubleToRadixCString, exact in every radix ----
; a radix outside 2..36 is a RangeError; radix 10, the specials and zero use the decimal text
(define (num-radix-text v rv)
  (let ((radix (if (%null? rv) 10 (to-integer rv))))
    (cond ((not (if (int? radix) (if (%lt radix RADIX-MIN) #f (%le radix RADIX-MAX)) #f)) (throw-range (quote toString-radix)))
          ((if (%eq? radix 10) #t (not (fin-nonzero? (tofloat v)))) (value-text v))
          (else (radix-text (tofloat v) radix)))))
(define (fin-nonzero? x) (if (fin? x) (not (%feq x 0.0)) #f))
(define (radix-char d) (if (%lt d 10) (+ 48 d) (+ 87 d)))
(define (radix-codes ds) (map radix-char ds))
; half the gap from |x| up to the next double, never below the least subnormal
(define (radix-delta ulp) (if (%flt (%fmul 0.5 ulp) (fpow2 MIN-SUBNORMAL-EXP)) (fpow2 MIN-SUBNORMAL-EXP) (%fmul 0.5 ulp)))
; the rounded-up tail: drop digits that reach the radix, bump the first that does not; (digits . carry)
(define (radix-carry acc r)
  (cond ((%null? acc) (%cons acc 1))
        ((%lt (%add (%car acc) 1) r) (%cons (%cons (%add (%car acc) 1) (%cdr acc)) 0))
        (else (radix-carry (%cdr acc) r))))
(define (radix-round-up? f dg) (if (%flt 0.5 f) #t (if (%feq f 0.5) (%eq? (%and dg 1) 1) #f)))
; the fraction digits of f (each emitted while f >= delta), reversed onto acc: (digits . carry)
(define (radix-frac f delta r acc)
  (let* ((f1 (%fmul f (%i2f r))) (d1 (%fmul delta (%i2f r))) (dg (%f2i f1))
         (f2 (%fsub f1 (%i2f dg))) (acc2 (%cons dg acc)))
    (cond ((if (radix-round-up? f2 dg) (%flt 1.0 (%fadd f2 d1)) #f) (radix-carry acc2 r))
          ((%flt f2 d1) (%cons acc2 0))
          (else (radix-frac f2 d1 r acc2)))))
(define (radix-fraction f delta r) (if (%flt f delta) (%cons () 0) (radix-frac f delta r ())))
; the integer part i divided by r while the quotient is at least 2^53: (i' . zeros)
(define (radix-int-zeros i r n)
  (let ((q (%fdiv i (%i2f r)))) (if (%flt q F2-53) (%cons i n) (radix-int-zeros q r (+ n 1)))))
; the digits of the integer i, most significant first, consed onto acc
(define (radix-int-digits i r acc)
  (let* ((rm (%frem i (%i2f r))) (acc2 (%cons (%f2i rm) acc)) (q (%fdiv (%fsub i rm) (%i2f r))))
    (if (%flt 0.0 q) (radix-int-digits q r acc2) acc2)))
; the text of a finite nonzero x in radix r
(define (radix-text x r)
  (let* ((ax (fabs x)) (ip (ffloor ax)) (frac (%fsub ax ip))
         (delta (radix-delta (fpow2 (%cdr (fdecompose ax)))))
         (fr (radix-fraction frac delta r))
         (iz (radix-int-zeros (%fadd ip (%i2f (%cdr fr))) r 0))
         (ints (radix-int-digits (%car iz) r (num-zeros (%cdr iz)))))
    (%symbytes (num-app (num-sign (%flt x 0.0))
                        (num-app (radix-codes ints) (num-dot (radix-codes (num-rev (%car fr)))))))))

; ---- toFixed, toExponential, toPrecision: exact digits of |x|, rounded half up ----
; digits (most significant first) of round-half-up(10^p r/s) for r/s in [0.1, 1); a carry adds a leading 1
(define (up-digits r s p)
  (let* ((ac (float-emit r s p ()))
         (rc (if (>= (big-cmp (big-shl (%cdr ac) 1) s) 0) (num-inc (%car ac)) (%cons (%car ac) 0)))
         (ds (num-rev (%car rc))))
    (if (= (%cdr rc) 1) (%cons 1 ds) ds)))
; (digits . e) of ax > 0 with f + 1 digits, x = d.ddd x 10^e
(define (round-parts ax f)
  (let* ((sc (float-scaled ax)) (ds (up-digits (num-nth sc 0) (num-nth sc 1) (+ f 1))) (carry (> (num-len ds) (+ f 1))))
    (%cons (if carry (take ds (+ f 1)) ds) (+ (num-nth sc 2) (if carry 0 -1)))))
; (digits . e) of ax >= 0: f + 1 digits, or the shortest digits when f is ()
(define (digit-parts ax f)
  (cond ((%feq ax 0.0) (%cons (num-zeros (if (%null? f) 1 (+ f 1))) 0))
        ((%null? f) (let ((sh (float-shortest ax))) (%cons (%car sh) (- (%cdr sh) 1))))
        (else (round-parts ax f))))
; a digit count from ToIntegerOrInfinity (-0 is 0): itself within lo..hi, else a RangeError
(define (digit-count f lo hi msg)
  (let ((g (if (flt? f) (if (%feq f 0.0) 0 f) f)))
    (if (if (int? g) (if (%lt g lo) #f (%le g hi)) #f) g (throw-range msg))))
; sign, integer digits, fraction digits in plain notation
(define (plain-codes neg ints frac)
  (num-app (num-sign neg) (num-app (num-codes ints) (num-dot (num-codes frac)))))
; d.ddd e+x notation
(define (exp-text-codes neg ds e)
  (num-app (num-sign neg)
           (num-app (%cons (+ 48 (%car ds)) (num-dot (num-codes (%cdr ds))))
                    (%cons 101 (num-exp-codes e 0)))))

; Number.prototype.toFixed: plain notation with f fraction digits, below 1e21
(define (to-fixed-text v fv)
  (let* ((x (tofloat v)) (f (digit-count (to-integer fv) 0 DIGITS-MAX (quote toFixed-digits))))
    (if (if (fin? x) (%flt (fabs x) FIXED-TEXT-LIMIT) #f) (%symbytes (fixed-codes x f)) (value-text x))))
(define (fixed-codes x f)
  (let* ((ax (fabs x)) (ds (if (%feq ax 0.0) () (fixed-round ax f)))
         (m (num-app (num-zeros (- (+ f 1) (num-len ds))) ds)) (k (- (num-len m) f)))
    (plain-codes (%flt x 0.0) (take m k) (drop m k))))
; the digits of round(ax 10^f) (none when that is 0)
(define (fixed-round ax f)
  (let ((sc (float-scaled ax)))
    (if (< (+ (num-nth sc 2) f) 0) () (up-digits (num-nth sc 0) (num-nth sc 1) (+ (num-nth sc 2) f)))))

; Number.prototype.toExponential: f + 1 significant digits, or the shortest digits when fv is undefined
(define (to-exp-text v fv)
  (let* ((x (tofloat v)) (f (to-integer fv)))
    (cond ((not (fin? x)) (value-text x))
          ((%null? fv) (%symbytes (exp-codes x ())))
          (else (%symbytes (exp-codes x (digit-count f 0 DIGITS-MAX (quote toExponential-digits))))))))
(define (exp-codes x f)
  (let ((pe (digit-parts (fabs x) f))) (exp-text-codes (%flt x 0.0) (%car pe) (%cdr pe))))

; Number.prototype.toPrecision: p significant digits, exponential when e < -6 or e >= p
(define (to-prec-text v pv)
  (let* ((x (tofloat v)) (p (if (%null? pv) 0 (to-integer pv))))
    (if (if (%null? pv) #f (fin? x))
        (%symbytes (prec-codes x (digit-count p 1 DIGITS-MAX (quote toPrecision-digits))))
        (value-text x))))
(define (prec-codes x p)
  (let* ((neg (%flt x 0.0)) (pe (digit-parts (fabs x) (- p 1))) (ds (%car pe)) (e (%cdr pe)))
    (cond ((if (%lt e EXP-NOTATION-MIN) #t (%le p e)) (exp-text-codes neg ds e))
          ((%le 0 e) (plain-codes neg (take ds (+ e 1)) (drop ds (+ e 1))))
          (else (num-app (num-sign neg) (num-app (quote (48 46)) (num-app (num-codes (num-zeros (- (- 0 e) 1))) (num-codes ds))))))))

; ---- parseFloat: the longest StrDecimalLiteral prefix, after leading white space ----
; the first index from p whose byte is not an ASCII digit (-1 past the end is not one)
(define (digits-end s p) (if (num-digit? (%symbyte s p)) (digits-end s (+ p 1)) p))
; the end of an exponent at p: p itself when absent or without digits
(define (exp-tail s p)
  (if (if (%eq? (%symbyte s p) 101) #t (%eq? (%symbyte s p) 69))
      (let* ((q (if (num-sign? (%symbyte s (+ p 1))) (+ p 2) (+ p 1))) (r (digits-end s q)))
        (if (= r q) p r))
      p))
; the end of the unsigned decimal numeral at p, or -1 when it has no digits
(define (decimal-end s p)
  (let* ((p1 (digits-end s p)) (dot (%eq? (%symbyte s p1) 46)) (p2 (if dot (digits-end s (+ p1 1)) p1)))
    (if (if (< p p1) #t (< (+ p1 1) p2)) (exp-tail s p2) -1)))
(define (ws-skip s i) (if (ws? (%symbyte s i)) (ws-skip s (+ i 1)) i))
(define (parse-float-text s)
  (let* ((p0 (ws-skip s 0)) (sg (%symbyte s p0)) (p1 (if (num-sign? sg) (+ p0 1) p0)))
    (cond ((str-at? s "Infinity" p1 0) (if (%eq? sg 45) NINF POSINF))
          ((%lt (decimal-end s p1) 0) NOTNUM)
          (else (num-norm-mul (text->float s p0 (decimal-end s p1)))))))
