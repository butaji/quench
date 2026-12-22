; js-lib-typed.qc: the typed family's core and its entry point (install-typed): the kind table that drives every element
; constructor, element read and write, and DataView get and set; the byte codecs; the index helpers the other typed files share;
; $262.detachArrayBuffer. The rest of the family: js-lib-typed-buffer.qc (ArrayBuffer, SharedArrayBuffer),
; js-lib-typed-array.qc (%TypedArray% and its element constructors), js-lib-typed-view.qc (DataView), js-lib-typed-atomics.qc.
; Storage: a buffer's bytes are a block with one byte per word, little-endian. Object data (obj-data): a buffer is
; a record [bytes len max detached] (max -1 for a fixed length); typed = [kind bytes byteOffset length buffer];
; dataview = [buffer bytes byteOffset length]. Integer-indexed access goes through js.qc's own-entry, obj-set and
; own-keys hooks (typed-entry, typed-set, typed-keys), defined in js-lib-typed-array.qc.
; Kind row: [base-name size read write proto ctor]; read (fn (bytes off)) gives a JS value, write (fn (bytes off v)) stores one.
; TY: 0 ArrayBuffer.prototype, 1 %TypedArray%.prototype, 2 DataView.prototype, 3 %TypedArray%, 4 SharedArrayBuffer.prototype.

(define TY (%alloc 5))

; ---- kind table ----
(define (kind-row base size rd wr) (let ((r (%alloc 6))) (begin (%store r 0 base) (%store r 1 size) (%store r 2 rd) (%store r 3 wr) (%store r 4 ()) (%store r 5 ()) r)))
(define (kind-base r) (%load r 0))
(define (kind-size r) (%load r 1))
(define (kind-read r) (%load r 2))
(define (kind-write r) (%load r 3))
(define (kind-proto r) (%load r 4))
(define (kind-array-name r) (%symcat (kind-base r) "Array"))
(define (ty-kinds)
  (list (kind-row (quote Int8) 1 (ty-rd-sint 1) (ty-wr-int 1))
        (kind-row (quote Uint8) 1 (ty-rd-uint-of 1) (ty-wr-int 1))
        (kind-row (quote Uint8Clamped) 1 (ty-rd-uint-of 1) ty-wr-clamp)
        (kind-row (quote Int16) 2 (ty-rd-sint 2) (ty-wr-int 2))
        (kind-row (quote Uint16) 2 (ty-rd-uint-of 2) (ty-wr-int 2))
        (kind-row (quote Int32) 4 (ty-rd-sint 4) (ty-wr-int 4))
        (kind-row (quote Uint32) 4 (ty-rd-uint-of 4) (ty-wr-int 4))
        (kind-row (quote Float32) 4 ty-rd-f32 ty-wr-f32)
        (kind-row (quote Float64) 8 ty-rd-f64 ty-wr-f64)))
(define (ty-f16-row) (kind-row (quote Float16) 2 ty-rd-f16 ty-wr-f16))
(define (ty-each rs f) (if (%null? rs) 0 (begin (f (%car rs)) (ty-each (%cdr rs) f))))

; ---- bytes: little-endian integers over the byte block ----
(define (ty-rd-loop b o i acc) (if (%lt i 0) acc (ty-rd-loop b o (%sub i 1) (%or (%shl acc 8) (%load b (%add o i))))))
(define (ty-rd-uint b o n) (ty-rd-loop b o (%sub n 1) 0))
(define (ty-signed u bits) (if (%le (%shl 1 (%sub bits 1)) u) (%sub u (%shl 1 bits)) u))
(define (ty-rd-sint n) (fn (b o) (ty-signed (ty-rd-uint b o n) (%mul n 8))))
(define (ty-wr-loop b o n u i) (if (%lt i n) (begin (%store b (%add o i) (%and (%shr u (%mul i 8)) 255)) (ty-wr-loop b o n u (%add i 1))) 0))
(define (ty-wr-uint b o n u) (ty-wr-loop b o n u 0))
(define (ty-wr-int n) (fn (b o v) (ty-wr-uint b o n (to-uint32 v))))
(define (ty-rd-uint-of n) (fn (b o) (ty-rd-uint b o n)))
(define (ty-rd-f64 b o) (num-norm (%bitsf (ty-rd-uint b o 8))))
(define (ty-wr-f64 b o v) (ty-wr-uint b o 8 (%fbits (tofloat (to-number v)))))
; float32: decode exactly, encode with round-half-even on the 24 significant bits
(define (ty-rd-f32 b o)
  (let* ((u (ty-rd-uint b o 4)) (ex (%and (%shr u 23) 255)) (mant (%and u 8388607)))
    (let ((x (cond ((%eq? ex 255) (if (%eq? mant 0) FINF NOTNUM))
                   ((%eq? ex 0) (fscale (%i2f mant) -149))
                   (else (fscale (%i2f (%or mant 8388608)) (%sub ex 150))))))
      (num-norm (if (%eq? (%shr u 31) 1) (fneg x) x)))))
(define (ty-wr-f32 b o v) (ty-wr-uint b o 4 (ty-f32-bits (tofloat (to-number v)))))
(define (ty-f32-bits x)
  (cond ((fnan? x) 0x7fc00000)
        ((finf? x) (if (%flt x 0.0) 0xff800000 0x7f800000))
        ((fneg0? x) 0x80000000)
        ((%feq x 0.0) 0)
        (else (let ((de (fdecompose (fabs x))))
                (%or (if (%flt x 0.0) 0x80000000 0) (ty-f32-pack (%car de) (%cdr de)))))))
(define (ty-f32-pack m e)
  (let ((qe (if (%lt (%add e 29) -149) -149 (%add e 29))))
    (ty-f32-fin (ty-f32-round m (%sub qe e)) qe)))
(define (ty-f32-round m sh)
  (if (%le 54 sh) 0
      (let* ((q (%shr m sh)) (r (%sub m (%shl q sh))) (half (%shl 1 (%sub sh 1))))
        (cond ((%lt half r) (%add q 1)) ((%eq? r half) (if (%eq? (%and q 1) 1) (%add q 1) q)) (else q)))))
; n = significand of n * 2^qe, n < 2^25: renormalize, then pack sign-less bits
(define (ty-f32-fin n qe)
  (cond ((%le 16777216 n) (ty-f32-fin (%shr n 1) (%add qe 1)))
        ((%le 8388608 n) (if (%le 255 (%add qe 150)) 0x7f800000 (%or (%shl (%add qe 150) 23) (%sub n 8388608))))
        (else n)))
; float16 (binary16): the same shape as float32 with an 11-bit significand and quantum 2^-24 at the bottom
(define (ty-rd-f16 b o)
  (let* ((u (ty-rd-uint b o 2)) (ex (%and (%shr u 10) 31)) (mant (%and u 1023))
         (x (cond ((%eq? ex 31) (if (%eq? mant 0) POSINF NOTNUM))
                  ((%eq? ex 0) (fscale (%i2f mant) -24))
                  (else (fscale (%i2f (%or mant 1024)) (%sub ex 25))))))
    (num-norm (if (%eq? (%shr u 15) 1) (fneg x) x))))
(define (ty-wr-f16 b o v) (ty-wr-uint b o 2 (ty-f16-bits (tofloat (to-number v)))))
(define (ty-f16-bits x)
  (cond ((fnan? x) 0x7e00)
        ((finf? x) (if (%flt x 0.0) 0xfc00 0x7c00))
        ((fneg0? x) 0x8000)
        ((%feq x 0.0) 0)
        (else (let ((de (fdecompose (fabs x))))
                (%or (if (%flt x 0.0) 0x8000 0) (ty-f16-pack (%car de) (%cdr de)))))))
(define (ty-bitlen m) (if (%eq? m 0) 0 (%add 1 (ty-bitlen (%shr m 1)))))
(define (ty-f16-pack m e)
  (let* ((q0 (%sub (%add e (ty-bitlen m)) 11)) (q (if (%lt q0 -24) -24 q0)))
    (ty-f16-fin (ty-f16-round m (%sub q e)) q)))
; m / 2^sh rounded to nearest, ties to even
(define (ty-f16-round m sh)
  (cond ((%le sh 0) (%shl m (%sub 0 sh)))
        ((%le 55 sh) 0)
        (else (let* ((q (%shr m sh)) (r (%sub m (%shl q sh))) (half (%shl 1 (%sub sh 1))))
                (cond ((%lt half r) (%add q 1)) ((%eq? r half) (if (%eq? (%and q 1) 1) (%add q 1) q)) (else q))))))
; mant * 2^q with mant < 4096: renormalize a carry, then pack the exponent field and the fraction
(define (ty-f16-fin mant q)
  (cond ((%le 2048 mant) (ty-f16-fin (%shr mant 1) (%add q 1)))
        ((%le 1024 mant) (if (%le 31 (%add q 25)) 0x7c00 (%or (%shl (%add q 25) 10) (%sub mant 1024))))
        (else mant)))
(define (ty-clamp x)
  (cond ((nan? x) 0)
        ((int? x) (if (%lt x 0) 0 (if (%lt 255 x) 255 x)))
        ((%flt x 0.0) 0)
        ((%flt 255.0 x) 255)
        (else (ty-round-even x))))
(define (ty-round-even x)
  (let* ((f (%f2i x)) (d (%fsub x (%i2f f))))
    (cond ((%flt 0.5 d) (%add f 1)) ((%flt d 0.5) f) ((%eq? (%and f 1) 1) (%add f 1)) (else f))))
(define (ty-wr-clamp b o v) (%store b o (ty-clamp (to-number v))))


; ---- indexes and ranges shared by the typed files ----
; ToIndex: an integer from 0 to 2^53 - 1 (undefined is 0)
(define (ty-index v)
  (if (%null? v) 0
      (let ((i (to-integer v)))
        (if (flt? i) (if (%feq i 0.0) 0 (throw-range (quote invalid-index)))
            (if (%lt i 0) (throw-range (quote invalid-index))
                (if (%lt 9007199254740991 i) (throw-range (quote invalid-index)) i))))))
; ToIntegerOrInfinity as an int: -0 is 0, the infinities are the safe-integer bounds
(define (ty-int-arg v)
  (let ((i (to-integer v)))
    (if (flt? i) (if (%flt i 0.0) -9007199254740991 (if (%flt 0.0 i) 9007199254740991 0)) i)))
; the relative index of v clamped to [0, n], or dflt when v is undefined
(define (ty-rel v n dflt)
  (if (%null? v) dflt
      (let ((i (ty-int-arg v)))
        (if (%lt i 0) (let ((j (%add n i))) (if (%lt j 0) 0 j)) (if (%lt n i) n i)))))
; [start, end) of a relative pair for a length n: (start . end), end never before start
(define (ty-span s e n)
  (let* ((st (ty-rel s n 0)) (en (ty-rel e n n)))
    (%cons st (if (%lt en st) st en))))
(define (ty-min a b) (if (%lt b a) b a))
(define (ty-loop n i f) (if (%lt i n) (begin (f i) (ty-loop n (%add i 1) f)) 0))
(define (ty-loop-down k f) (if (%lt k 0) 0 (begin (f k) (ty-loop-down (%sub k 1) f))))
(define (ty-copy dst doff src soff n)
  (if (%lt 0 n) (begin (%store dst doff (%load src soff)) (ty-copy dst (%add doff 1) src (%add soff 1) (%sub n 1))) 0))
; the callback of an array-like method: callable, or a TypeError
(define (ty-need-fn f) (if (callable? f) f (throw-type (quote not-a-function))))
; SameValueZero
(define (ty-same-zero a b) (if (if (num? a) (num? b) #f) (if (nan? a) (nan? b) (js-seq a b)) (%eq? a b)))

; ---- install ----
(define (install-typed g)
  (begin
    (%store TY 0 (mkobj OBJP (quote object) (quote ())))
    (%store TY 1 (mkobj OBJP (quote object) (quote ())))
    (%store TY 2 (mkobj OBJP (quote object) (quote ())))
    (%store TY 4 (mkobj OBJP (quote object) (quote ())))
    (ty-install-buffer g) (ty-install-base g) (ty-install-kinds g) (dv-install g) (at-install g) (ty-install-host g)
    g))
; the host hook test262 uses to detach a buffer: $262.detachArrayBuffer(buffer)
(define (ty-install-host g)
  (let ((H (mkobj OBJP (quote object) (quote ()))))
    (begin (def-builtins H (list (bi (quote detachArrayBuffer) 1 (quote any) (quote (any)) ty-host-detach)))
           (def-data g "$262" H 5)
           H)))
(define (ty-host-detach t ab)
  (begin (if (cls? ab (quote arraybuffer)) 0 (throw-type (quote not-an-ArrayBuffer)))
         (%store (obj-data ab) 3 1) (%store (obj-data ab) 1 0)
         (quote ())))
