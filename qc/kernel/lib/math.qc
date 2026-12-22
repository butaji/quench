; math.qc: the float libm (m-*) on the kernel's float ops. fdlibm (FreeBSD msun) and musl algorithms, C99 Annex F
; special values. Words: hi = high 32 bits (unsigned), lo = low 32 bits. Internal helpers are prefixed by their group.
;   (hiw x) (ahi x) (lo32 x) words  (words hi lo) (zero-lo x) (set-lo x lo) (set-hi x hi) (neg-bit? x)
;   (poly t cs) = c1 + t*(c2 + t*(...)) over a list   (lref xs i) = i-th element of a list
(define MAG-MASK 9223372036854775807) (define HI-ONLY -4294967296) (define TWO54 18014398509481984.0) (define TWO24 16777216.0)
(define (hiw x) (%and (%shr (%fbits x) 32) 0xffffffff))
(define (ahi x) (%and (hiw x) 0x7fffffff))
(define (lo32 x) (%and (%fbits x) 0xffffffff))
(define (words hi lo) (%bitsf (%or (%shl hi 32) lo)))
(define (zero-lo x) (%bitsf (%and (%fbits x) HI-ONLY)))
(define (set-lo x lo) (%bitsf (%or (%and (%fbits x) HI-ONLY) lo)))
(define (set-hi x hi) (words hi (lo32 x)))
(define (neg-bit? x) (%lt (%fbits x) 0))
(define (poly t cs) (if (%null? (%cdr cs)) (%car cs) (%fadd (%car cs) (%fmul t (poly t (%cdr cs))))))
(define (lref xs i) (if (%eq i 0) (%car xs) (lref (%cdr xs) (%sub i 1))))
(define (m-nan) (%fdiv 0.0 0.0))

; ---- exp (fdlibm e_exp.c): x = k ln2 + hi - lo
(define EXP-OVER 7.09782712893383973096e+02) (define EXP-UNDER -7.45133219101941108420e+02)
(define LN2HI 6.93147180369123816490e-01) (define LN2LO 1.90821492927058770002e-10)
(define INVLN2 1.44269504088896338700e+00)
(define EXP-C (list 1.66666666666666657415e-01 -2.77777777770155933842e-03 6.61375632143793436117e-05 -1.65339022054652515390e-06
  4.13813679705723846039e-08))
; reduction for 0.5 ln2 < |x|: (list k hi lo x') with x' = hi - lo
(define (exp-reduce x) (let* ((k (if (%lt (ahi x) 0x3ff0a2b2) (if (neg-bit? x) -1 1) (%f2i (%fadd (%fmul INVLN2 x) (if (neg-bit?
  x) -0.5 0.5))))) (t (%i2f k)) (hi (%fsub x (%fmul t LN2HI))) (lo (%fmul t LN2LO))) (list k hi lo (%fsub hi lo))))
(define (exp-c x) (let ((t (%fmul x x))) (%fsub x (%fmul t (poly t EXP-C)))))
(define (exp-small x) (let ((c (exp-c x))) (%fsub 1.0 (%fsub (%fdiv (%fmul x c) (%fsub c 2.0)) x))))
(define (exp-scaled x r) (let* ((xr (lref r 3)) (c (exp-c xr)) (inner (%fsub (%fsub (lref r 2) (%fdiv (%fmul xr c) (%fsub 2.0 c)))
  (lref r 1)))) (fscale (%fsub 1.0 inner) (lref r 0))))
(define (m-exp x) (cond ((fnan? x) x) ((finf? x) (if (neg-bit? x) 0.0 x)) ((%flt EXP-OVER x) FINF) ((%flt x EXP-UNDER) 0.0) ((%lt
  (ahi x) 0x3e300000) (%fadd 1.0 x)) ((%le (ahi x) 0x3fd62e42) (exp-small x)) (else (exp-scaled x (exp-reduce x)))))

; ---- expm1 (musl, fdlibm s_expm1.c)
(define EXPM1-Q (list -3.33333333333331316428e-02 1.58730158725481460165e-03 -7.93650757867487942473e-05
  4.00821782732936239552e-06 -2.01099218183624371326e-07))
(define (expm1-reduce x)   ; (list k x' c)
(if (%lt 0x3fd62e42 (ahi x)) (let* ((r (exp-reduce x)) (xr (lref r 3))) (list (lref r 0) xr (%fsub (%fsub (lref r 1) xr) (lref r
  2)))) (list 0 x 0.0)))
(define (expm1-scaled x k e)   ; musl's final scaling by 2^k, e already corrected
(cond ((%eq k -1) (%fsub (%fmul 0.5 (%fsub x e)) 0.5)) ((%eq k 1) (if (%flt x -0.25) (%fmul -2.0 (%fsub e (%fadd x 0.5))) (%fadd
  1.0 (%fmul 2.0 (%fsub x e))))) ((if (%lt k 0) #t (%lt 56 k)) (%fsub (fscale (%fadd (%fsub x e) 1.0) k) 1.0)) ((%lt k 20) (fscale
  (%fadd (%fsub x e) (%fsub 1.0 (fpow2 (%neg k)))) k)) (else (fscale (%fadd (%fsub x (%fadd e (fpow2 (%neg k)))) 1.0) k))))
(define (expm1-core x) (let* ((r (expm1-reduce x)) (k (lref r 0)) (xr (lref r 1)) (c (lref r 2)) (hfx (%fmul 0.5 xr)) (hxs (%fmul
  xr hfx)) (r1 (%fadd 1.0 (%fmul hxs (poly hxs EXPM1-Q)))) (t (%fsub 3.0 (%fmul r1 hfx))) (e (%fmul hxs (%fdiv (%fsub r1 t) (%fsub
  6.0 (%fmul xr t)))))) (if (%eq k 0) (%fsub xr (%fsub (%fmul xr e) hxs)) (expm1-scaled xr k (%fsub (%fsub (%fmul xr (%fsub e c))
  c) hxs)))))
(define (m-expm1 x) (cond ((fnan? x) x) ((%le 0x4043687a (ahi x)) (cond ((neg-bit? x) -1.0) ((%flt EXP-OVER x) FINF) (else
  (expm1-core x)))) ((%lt (ahi x) 0x3c900000) x) (else (expm1-core x))))

; ---- logarithms: one reduction (musl log10 form) and one combination, shared by ln, log2, log10
(define LG-ODD (list 6.666666666666735130e-01 2.857142874366239149e-01 1.818357216161805012e-01 1.479819860511658591e-01))
(define LG-EVEN (list 3.999999999940941908e-01 2.222219843214978396e-01 1.531383769920937332e-01))
; R(s) of fdlibm k_log.h: R = t2 + t1 with z = s^2, w = z^2 (the Lg1..Lg7 polynomial)
(define (lg-R s) (let* ((z (%fmul s s)) (w (%fmul z z))) (%fadd (%fmul z (poly w LG-ODD)) (%fmul w (poly w LG-EVEN)))))
; x = 2^k m, m in [sqrt2/2, sqrt2): (list k hi lo) with f = m - 1 and log(m) ~ hi + lo
(define (log-parts x) (let* ((sub (%lt (hiw x) 0x00100000)) (x1 (if sub (%fmul x TWO54) x)) (hx (%add (hiw x1) (%sub 0x3ff00000
  0x3fe6a09e))) (k (%add (if sub -54 0) (%sub (%shr hx 20) 1023))) (f (%fsub (set-hi x1 (%add (%and hx 0xfffff) 0x3fe6a09e)) 1.0))
  (hfsq (%fmul (%fmul 0.5 f) f)) (s (%fdiv f (%fadd 2.0 f))) (r (lg-R s)) (hi (zero-lo (%fsub f hfsq)))) (list k hi (%fadd (%fsub
  (%fsub f hi) hfsq) (%fmul s (%fadd hfsq r))))))
; k = (ivhi ivlo yhi ylo): log = k*y + hi*ivhi + (lo+hi)*ivlo + lo*ivhi, summed with the split as musl log10 does
(define (log-combine p k) (let* ((dk (%i2f (lref p 0))) (hi (lref p 1)) (lo (lref p 2)) (ivhi (lref k 0)) (ivlo (lref k 1)) (y
  (%fmul dk (lref k 2))) (vhi (%fmul hi ivhi)) (vlo (%fadd (%fadd (%fmul dk (lref k 3)) (%fmul (%fadd lo hi) ivlo)) (%fmul lo
  ivhi))) (w (%fadd y vhi))) (%fadd (%fadd vlo (%fadd (%fsub y w) vhi)) w)))
(define (log-with x k) (cond ((fnan? x) x) ((%feq x 0.0) (%fdiv -1.0 0.0)) ((%flt x 0.0) (m-nan)) ((finf? x) x) (else (log-combine
  (log-parts x) k))))
(define LOG-K-LN (list 1.0 0.0 LN2HI LN2LO))
(define LOG-K-2 (list 1.44269504072144627571e+00 1.67517131648865118353e-10 1.0 0.0))
(define LOG-K-10 (list 4.34294481878168880939e-01 2.50829467116452752298e-11 3.01029995663611771306e-01
  3.69423907715893078616e-13))
(define (m-log x) (log-with x LOG-K-LN))
(define (m-log2 x) (log-with x LOG-K-2))
(define (m-log10 x) (log-with x LOG-K-10))

; ---- log1p (musl): 1+x reduced to [sqrt2/2, sqrt2) as (list k f c)
(define (log1p-split x) (if (if (neg-bit? x) (%le (hiw x) 0xbfd2bec4) (%lt (hiw x) 0x3fda827a)) (list 0 x 0.0) (let* ((u (%fadd
  1.0 x)) (uh (%add (hiw u) (%sub 0x3ff00000 0x3fe6a09e))) (k (%sub (%shr uh 20) 1023)) (c (if (%lt k 54) (%fdiv (if (%le 2 k)
  (%fsub 1.0 (%fsub u x)) (%fsub x (%fsub u 1.0))) u) 0.0)) (f (%fsub (set-hi u (%add (%and uh 0xfffff) 0x3fe6a09e)) 1.0))) (list
  k f c))))
(define (log1p-core r) (let* ((k (lref r 0)) (f (lref r 1)) (c (lref r 2)) (dk (%i2f k)) (hfsq (%fmul (%fmul 0.5 f) f)) (s (%fdiv
  f (%fadd 2.0 f))) (rr (lg-R s))) (%fadd (%fadd (%fsub (%fadd (%fmul s (%fadd hfsq rr)) (%fadd (%fmul dk LN2LO) c)) hfsq) f)
  (%fmul dk LN2HI))))
(define (m-log1p x) (cond ((fnan? x) x) ((%le 0xbff00000 (hiw x)) (if (%feq x -1.0) (%fdiv -1.0 0.0) (m-nan))) ((finf? x) x) ((%lt
  (ahi x) 0x3ca00000) x) (else (log1p-core (log1p-split x)))))

; ---- pow (fdlibm e_pow.c). Special cases settled first (pow-special, #f when general), then
; log2|x| as a double-double (pow-log2), y*log2 x, overflow tests, and 2^z (pow-exp2).
(define TWO53 9007199254740992.0)
(define POW-BP (list 1.0 1.5)) (define POW-DPH (list 0.0 5.84962487220764160156e-01))
(define POW-DPL (list 0.0 1.35003920212974897128e-08))
(define POW-L (list 5.99999999999994648725e-01 4.28571428578550184252e-01 3.33333329818377432918e-01 2.72728123808534006489e-01
  2.30660745775561754067e-01 2.06975017800338417784e-01))
(define POW-P (list 1.66666666666666019037e-01 -2.77777777770155933842e-03 6.61375632143793436117e-05 -1.65339022054652515390e-06
  4.13813679705723846039e-08))
(define POW-LG2 6.93147180559945286227e-01) (define POW-LG2H 6.93147182464599609375e-01)
(define POW-LG2L -1.90465429995776804525e-09) (define POW-OVT 8.0085662595372944372e-17)
(define POW-CP 9.61796693925975554329e-01) (define POW-CPH 9.61796700954437255859e-01)
(define POW-CPL -7.02846165095275826516e-09)
(define POW-IVLN2 1.44269504088896338700e+00) (define POW-IVLN2H 1.44269502162933349609e+00)
(define POW-IVLN2L 1.92596299112661746887e-08)
; yisint: 0 y not an integer, 1 odd, 2 even (only for x < 0)
(define (pow-yisint x y) (let* ((iy (ahi y)) (ly (lo32 y)) (k (%sub (%shr iy 20) 1023))) (cond ((%le 0 (%fbits x)) 0) ((%le
  0x43400000 iy) 2) ((%lt iy 0x3ff00000) 0) ((%lt 20 k) (pow-even-or-odd ly (%sub 52 k) ly)) ((%eq ly 0) (pow-even-or-odd iy (%sub
  20 k) iy)) (else 0))))
; j = v >> s: 2 - (j & 1) when v has no bits below s, else 0
(define (pow-even-or-odd v s w) (let ((j (%shr v s))) (if (%eq (%shl j s) w) (%sub 2 (%and j 1)) 0)))
(define (pow-sign x yi) (if (if (neg-bit? x) (%eq yi 1) #f) -1.0 1.0))
(define (pow-inf-y x y ix) (cond ((%eq ix 0x3ff00000) 1.0) ((%le 0x3ff00000 ix) (if (neg-bit? y) 0.0 y)) (else (if (neg-bit? y)
  (fneg y) 0.0))))
; x in {+-0, +-1, +-inf}: |x| with the signs of C99
(define (pow-axis-val x yneg yi) (let* ((z (let ((a (fabs x))) (if yneg (%fdiv 1.0 a) a)))) (cond ((%le 0 (%fbits x)) z) ((if (%eq
  (ahi x) 0x3ff00000) (%eq yi 0) #f) (m-nan)) ((%eq yi 1) (fneg z)) (else z))))
(define (pow-huge x y ix iy sg)   ; |y| > 2^31 and x far from 1: the result is over/underflow, else #f
(let ((yneg (neg-bit? y))) (cond ((if (%lt 0x43f00000 iy) (%le ix 0x3fefffff) #f) (if yneg FINF 0.0)) ((if (%lt 0x43f00000 iy)
  (%le 0x3ff00000 ix) #f) (if yneg 0.0 FINF)) ((%lt ix 0x3fefffff) (%fmul sg (if yneg FINF 0.0))) ((%lt 0x3ff00000 ix) (%fmul sg
  (if yneg 0.0 FINF))) (else #f))))
(define (pow-special x y) (let* ((hy (hiw y)) (iy (ahi y)) (ix (ahi x)) (yi (pow-yisint x y)) (yneg (neg-bit? y)) (ly0 (%eq (lo32
  y) 0)) (lx0 (%eq (lo32 x) 0))) (cond ((%feq y 0.0) 1.0) ((%feq x 1.0) 1.0) ((or (fnan? x) (fnan? y)) (%fadd x y)) ((and ly0 (%eq
  iy 0x7ff00000)) (pow-inf-y x y ix)) ((and ly0 (%eq iy 0x3ff00000)) (if yneg (%fdiv 1.0 x) x)) ((and ly0 (%eq hy 0x40000000))
  (%fmul x x)) ((and ly0 (%eq hy 0x3fe00000) (%le 0 (%fbits x))) (%fsqrt x)) ((and lx0 (or (%eq ix 0x7ff00000) (%eq ix 0) (%eq ix
  0x3ff00000))) (pow-axis-val x yneg yi)) ((and (neg-bit? x) (%eq yi 0)) (m-nan)) ((%lt 0x41e00000 iy) (pow-huge x y ix iy
  (pow-sign x yi))) (else #f))))
; log2|x| = t1 + t2 for |x| in [2^-1074, inf), with n folded in (normal branch)
(define (pow-near1 ax)   ; |x| within 2^-20 of 1
(let* ((t (%fsub ax 1.0)) (w (%fmul (%fmul t t) (%fsub 0.5 (%fmul t (%fsub 0.3333333333333333333333 (%fmul t 0.25)))))) (u (%fmul
  POW-IVLN2H t)) (v (%fsub (%fmul t POW-IVLN2L) (%fmul w POW-IVLN2))) (t1 (zero-lo (%fadd u v)))) (list t1 (%fsub v (%fsub t1
  u)))))
(define (pow-normal ax0 ix0) (let* ((sub (%lt ix0 0x00100000)) (ax1 (if sub (%fmul ax0 TWO53) ax0)) (ix1 (if sub (hiw ax1) ix0))
  (n1 (%add (if sub -53 0) (%sub (%shr ix1 20) 1023))) (j (%and ix1 0xfffff)) (ixn (%or j 0x3ff00000)) (k (if (%lt 0x3988e j) (if
  (%lt j 0xbb67a) 1 0) 0)) (n (if (%le 0xbb67a j) (%add n1 1) n1)) (ixk (if (%le 0xbb67a j) (%sub ixn 0x100000) ixn)) (ax (set-hi
  ax1 ixk)) (bp (lref POW-BP k)) (dh (lref POW-DPH k)) (dl (lref POW-DPL k)) (u (%fsub ax bp)) (v (%fdiv 1.0 (%fadd ax bp))) (ss
  (%fmul u v)) (sh (zero-lo ss)) (th (words (%add (%add (%or (%shr ixk 1) 0x20000000) 0x80000) (%shl k 18)) 0)) (tl (%fsub ax
  (%fsub th bp))) (sl (%fmul v (%fsub (%fsub u (%fmul sh th)) (%fmul sh tl)))) (s2 (%fmul ss ss)) (r (%fadd (%fmul (%fmul s2 s2)
  (poly s2 POW-L)) (%fmul sl (%fadd sh ss)))) (s2h (%fmul sh sh)) (th2 (zero-lo (%fadd (%fadd 3.0 s2h) r))) (tl2 (%fsub r (%fsub
  (%fsub th2 3.0) s2h))) (u2 (%fmul sh th2)) (v2 (%fadd (%fmul sl th2) (%fmul tl2 ss))) (ph (zero-lo (%fadd u2 v2))) (pl (%fsub v2
  (%fsub ph u2))) (zh (%fmul POW-CPH ph)) (zl (%fadd (%fadd (%fmul POW-CPL ph) (%fmul pl POW-CP)) dl)) (t (%i2f n)) (t1 (zero-lo
  (%fadd (%fadd (%fadd zh zl) dh) t)))) (list t1 (%fsub zl (%fsub (%fsub (%fsub t1 t) dh) zh)))))
(define (pow-log2 ax ix huge) (if (if huge (%le 0x3fefffff ix) #f) (pow-near1 ax) (pow-normal ax ix)))
; 2^(z) for z = p_l + p_h (fdlibm): scale by n = round(z), polynomial on the rest; j = hi word of z
(define (pow-exp2 sg pl ph0 j) (let* ((i (%and j 0x7fffffff)) (k0 (%sub (%shr i 20) 1023)) (big (%lt 0x3fe00000 i)) (n0 (if big
  (%add j (%shr 0x00100000 (%add k0 1))) 0)) (k (if big (%sub (%shr (%and n0 0x7fffffff) 20) 1023) k0)) (tt (if big (words (%and
  n0 (%xor (%shr 0xfffff k) -1)) 0) 0.0)) (n (if big (let ((m (%shr (%or (%and n0 0xfffff) 0x100000) (%sub 20 k)))) (if (%lt j 0)
  (%neg m) m)) 0)) (ph (%fsub ph0 tt)) (t (zero-lo (%fadd pl ph))) (u (%fmul t POW-LG2H)) (v (%fadd (%fmul (%fsub pl (%fsub t ph))
  POW-LG2) (%fmul t POW-LG2L))) (z (%fadd u v)) (w (%fsub v (%fsub z u))) (tz (%fmul z z)) (t1 (%fsub z (%fmul tz (poly tz
  POW-P)))) (r (%fsub (%fdiv (%fmul z t1) (%fsub t1 2.0)) (%fadd w (%fmul z w)))) (zz (%fsub 1.0 (%fsub r z))) (jj (%add (%shr
  (%fbits zz) 32) (%shl n 20)))) (%fmul sg (if (%le (%shr jj 20) 0) (fscale zz n) (set-hi zz jj)))))
; overflow and underflow tests of z = p_l + p_h (rest = z - p_h), then 2^z
(define (pow-scale sg pl ph) (let* ((z (%fadd pl ph)) (j (%shr (%fbits z) 32)) (i (lo32 z)) (rest (%fsub z ph))) (cond ((%le
  0x40900000 j) (cond ((not-zero? (%or (%sub j 0x40900000) i)) (%fmul sg FINF)) ((%flt rest (%fadd pl POW-OVT)) (%fmul sg FINF))
  (else (pow-exp2 sg pl ph j)))) ((%le 0x4090cc00 (%and j 0x7fffffff)) (cond ((not-zero? (%or (%sub (%and j 0xffffffff)
  0xc090cc00) i)) (%fmul sg 0.0)) ((%flt rest pl) (pow-exp2 sg pl ph j)) (else (%fmul sg 0.0)))) (else (pow-exp2 sg pl ph j)))))
(define (not-zero? v) (if (%eq v 0) 0 1))
(define (pow-general x y) (let* ((ax (fabs x)) (huge (%lt 0x41e00000 (ahi y))) (sg (pow-sign x (pow-yisint x y))) (t12 (pow-log2
  ax (ahi x) huge)) (t1 (lref t12 0)) (t2 (lref t12 1)) (yh (zero-lo y))) (pow-scale sg (%fadd (%fmul (%fsub y yh) t1) (%fmul y
  t2)) (%fmul yh t1))))
(define (m-pow x y) (let ((s (pow-special x y))) (if s s (pow-general x y))))

; ---- sin, cos, tan: kernels on |x| <= pi/4 (k-sin k-cos k-tan), argument reduction (rem-pio2)
(define SIN-S1 -1.66666666666666324348e-01) (define SIN-S2 8.33333333332248946124e-03)
(define SIN-S3 -1.98412698298579493134e-04) (define SIN-S4 2.75573137070700676789e-06)
(define SIN-S5 -2.50507602534068634195e-08) (define SIN-S6 1.58969099521155010221e-10)
(define SIN-A (list SIN-S2 SIN-S3 SIN-S4)) (define SIN-B (list SIN-S5 SIN-S6))
(define COS-C1 4.16666666666666019037e-02) (define COS-C2 -1.38888888888741095749e-03)
(define COS-C3 2.48015872894767294178e-05) (define COS-C4 -2.75573143513906633035e-07)
(define COS-C5 2.08757232129817482790e-09) (define COS-C6 -1.13596475577881948265e-11)
(define COS-A (list COS-C1 COS-C2 COS-C3)) (define COS-B (list COS-C4 COS-C5 COS-C6))
(define (k-sin x y iy) (let* ((z (%fmul x x)) (w (%fmul z z)) (r (%fadd (poly z SIN-A) (%fmul (%fmul z w) (poly z SIN-B)))) (v
  (%fmul z x))) (if (%eq iy 0) (%fadd x (%fmul v (%fadd SIN-S1 (%fmul z r)))) (%fsub x (%fsub (%fsub (%fmul z (%fsub (%fmul 0.5 y)
  (%fmul v r))) y) (%fmul v SIN-S1))))))
(define (k-cos x y) (let* ((z (%fmul x x)) (w (%fmul z z)) (r (%fadd (%fmul z (poly z COS-A)) (%fmul (%fmul w w) (poly z COS-B))))
  (hz (%fmul 0.5 z)) (w1 (%fsub 1.0 hz))) (%fadd w1 (%fadd (%fsub (%fsub 1.0 w1) hz) (%fsub (%fmul z r) (%fmul x y))))))
(define TAN-T0 3.33333333333334091986e-01) (define TAN-PIO4 7.85398163397448278999e-01)
(define TAN-PIO4-LO 3.06161699786838301793e-17)
(define TAN-ODD (list 1.33333333333201242699e-01 2.18694882948595424599e-02 3.59207910759131235356e-03 5.88041240820264096874e-04
  7.81794442939557092300e-05 -1.85586374855275456654e-05))
(define TAN-EVEN (list 5.39682539762260521377e-02 8.86323982359930005737e-03 1.45620945432529025516e-03 2.46463134818469906812e-04
  7.14072491382608190305e-05 2.59073051863633712884e-05))
(define (k-tan x0 y0 odd) (let* ((big (%le 0x3fe59428 (ahi x0))) (sg (neg-bit? x0)) (x1 (if (if big sg #f) (fneg x0) x0)) (y1 (if
  (if big sg #f) (fneg y0) y0)) (x (if big (%fadd (%fsub TAN-PIO4 x1) (%fsub TAN-PIO4-LO y1)) x1)) (y (if big 0.0 y1)) (z (%fmul x
  x)) (w (%fmul z z)) (r (poly w TAN-ODD)) (v (%fmul z (poly w TAN-EVEN))) (s (%fmul z x)) (r2 (%fadd (%fadd y (%fmul z (%fadd
  (%fmul s (%fadd r v)) y))) (%fmul s TAN-T0))) (w2 (%fadd x r2))) (cond (big (let* ((sn (%fsub 1.0 (%fmul 2.0 (%i2f odd)))) (vv
  (%fsub sn (%fmul 2.0 (%fadd x (%fsub r2 (%fdiv (%fmul w2 w2) (%fadd w2 sn)))))))) (if sg (fneg vv) vv))) ((%eq odd 0) w2) (else
  (let* ((w0 (zero-lo w2)) (vv (%fsub r2 (%fsub w0 x))) (a (%fdiv -1.0 w2)) (a0 (zero-lo a))) (%fadd a0 (%fmul a (%fadd (%fadd 1.0
  (%fmul a0 w0)) (%fmul a0 vv)))))))))
(define (m-sin x) (let ((ax (ahi x))) (cond ((%le ax 0x3fe921fb) (if (%lt ax 0x3e500000) x (k-sin x 0.0 0))) ((%le 0x7ff00000 ax)
  (m-nan)) (else (let* ((r (rem-pio2 x)) (n (%and (lref r 0) 3)) (y0 (lref r 1)) (y1 (lref r 2))) (cond ((%eq n 0) (k-sin y0 y1
  1)) ((%eq n 1) (k-cos y0 y1)) ((%eq n 2) (fneg (k-sin y0 y1 1))) (else (fneg (k-cos y0 y1)))))))))
(define (m-cos x) (let ((ax (ahi x))) (cond ((%le ax 0x3fe921fb) (if (%lt ax 0x3e46a09e) (if (%eq (%f2i x) 0) 1.0 (k-cos x 0.0))
  (k-cos x 0.0))) ((%le 0x7ff00000 ax) (m-nan)) (else (let* ((r (rem-pio2 x)) (n (%and (lref r 0) 3)) (y0 (lref r 1)) (y1 (lref r
  2))) (cond ((%eq n 0) (k-cos y0 y1)) ((%eq n 1) (fneg (k-sin y0 y1 1))) ((%eq n 2) (fneg (k-cos y0 y1))) (else (k-sin y0 y1
  1))))))))
(define (m-tan x) (let ((ax (ahi x))) (cond ((%le ax 0x3fe921fb) (if (%lt ax 0x3e400000) x (k-tan x 0.0 0))) ((%le 0x7ff00000 ax)
  (m-nan)) (else (let ((r (rem-pio2 x))) (k-tan (lref r 1) (lref r 2) (%and (lref r 0) 1)))))))

; ---- rem_pio2: x = n pi/2 + y0 + y1 as (list n y0 y1). Medium: Cody-Waite rounds; small: n = +-1..4;
; large (|x| >= 2^20 pi/2): the 2/pi table, __rem_pio2_large below.
(define REM-TO-INT 6755399441055744.0) (define INV-PIO2 6.36619772367581382433e-01)
(define PIO2-1 1.57079632673412561417e+00) (define PIO2-1T 6.07710050650619224932e-11)
(define PIO2-2 6.07710050630396597660e-11) (define PIO2-2T 2.02226624879595063154e-21)
(define PIO2-3 2.02226624871116645580e-21) (define PIO2-3T 8.47842766036889956997e-32)
(define (rp-exp y) (%and (%shr (%fbits y) 52) 0x7ff))
(define (rp-round t fq c ct)   ; one more round: (list r w), the value is r - w
(let* ((w0 (%fmul fq c)) (r (%fsub t w0))) (list r (%fsub (%fmul fq ct) (%fsub (%fsub t r) w0)))))
(define (rp-finish fq r w) (let ((y0 (%fsub r w))) (list (%f2i fq) y0 (%fsub (%fsub r y0) w))))
(define (rp-medium x) (let* ((fq (%fsub (%fadd (%fmul x INV-PIO2) REM-TO-INT) REM-TO-INT)) (ex (%shr (ahi x) 20)) (r1 (%fsub x
  (%fmul fq PIO2-1))) (w1 (%fmul fq PIO2-1T)) (rw2 (rp-round r1 fq PIO2-2 PIO2-2T)) (rw3 (rp-round (lref rw2 0) fq PIO2-3
  PIO2-3T)) (use2 (%lt 16 (%sub ex (rp-exp (%fsub r1 w1))))) (use3 (if use2 (%lt 49 (%sub ex (rp-exp (%fsub (lref rw2 0) (lref rw2
  1))))) 0)) (rw (if use3 rw3 (if use2 rw2 (list r1 w1))))) (rp-finish fq (lref rw 0) (lref rw 1))))
(define (rp-small x n) (let* ((c (%i2f n)) (z (%fsub x (%fmul c PIO2-1))) (y0 (%fsub z (%fmul c PIO2-1T)))) (list n y0 (%fsub
  (%fsub z y0) (%fmul c PIO2-1T)))))
; the multiple n (1..4) of pi/2 that fdlibm reduces with one or two roundings, 0 for the medium path
(define (rp-multiple ax) (cond ((%le ax 0x400f6a7a) (cond ((%eq (%and ax 0xfffff) 0x921fb) 0) ((%le ax 0x4002d97c) 1) (else 2)))
  ((%le ax 0x401c463b) (cond ((%le ax 0x4015fdbc) (if (%eq ax 0x4012d97c) 0 3)) ((%eq ax 0x401921fb) 0) (else 4))) (else 0)))
(define (rem-pio2 x) (let* ((ax (ahi x)) (n (rp-multiple ax))) (cond ((%le 0x7ff00000 ax) (list 0 (m-nan) (m-nan))) ((%le
  0x413921fb ax) (rp-large x ax)) ((%eq n 0) (rp-medium x)) (else (rp-small x (if (neg-bit? x) (%neg n) n))))))
(define (rp-large x ax) (let* ((z0 (%bitsf (%or (%and (%fbits x) 0x000fffffffffffff) (%shl 1046 52)))) (t0 (%i2f (%f2i z0))) (z1
  (%fmul (%fsub z0 t0) TWO24)) (t1 (%i2f (%f2i z1))) (z2 (%fmul (%fsub z1 t1) TWO24)) (tx (list t0 t1 z2)) (nx (cond ((not-zero-f?
  z2) 3) ((not-zero-f? t1) 2) (else 1))) (r (rpl-large (rp-take tx nx) (%sub (%shr ax 20) 1046)))) (if (neg-bit? x) (list (%neg
  (lref r 0)) (fneg (lref r 1)) (fneg (lref r 2))) r)))
(define (not-zero-f? v) (if (%feq v 0.0) #f #t))
(define (rp-take xs n) (if (%eq n 0) () (%cons (%car xs) (rp-take (%cdr xs) (%sub n 1)))))
; 2/pi as 24-bit chunks (fdlibm ipio2): enough for every double
(define IPIO2 (list 0xa2f983 0x6e4e44 0x1529fc 0x2757d1 0xf534dd 0xc0db62 0x95993c 0x439041 0xfe5163 0xabdebb 0xc561b7 0x246e3a
  0x424dd2 0xe00649 0x2eea09 0xd1921c 0xfe1deb 0x1cb129 0xa73ee8 0x8235f5 0x2ebb44 0x84e99c 0x7026b4 0x5f7e41 0x3991d6 0x398353
  0x39f49c 0x845f8b 0xbdf928 0x3b1ff8 0x97ffde 0x05980f 0xef2f11 0x8b5a0a 0x6d1f6d 0x367ecf 0x27cb09 0xb74f46 0x3f669e 0x5fea2d
  0x7527ba 0xc7ebe5 0xf17b3d 0x0739f7 0x8a5292 0xea6bfb 0x5fb11f 0x8d5d08 0x560330 0x46fc7b 0x6babf0 0xcfbc20 0x9af436 0x1da9e3
  0x91615e 0xe61b08 0x659985 0x5f14a0 0x68408d 0xffd880 0x4d7327 0x310606 0x1556ca 0x73a8c9 0x60e27b 0xc08c6b ))
; __rem_pio2_large (musl, prec 1): xs = 24-bit chunks of |x| scaled into [2^23, 2^24), e0 its exponent offset.
; Blocks hold the arrays (F: 2/pi chunks, Q: partial products, IQ: 24-bit digits, FQ: the sums).
(define RPL-N 64) (define RPL-JK 4) (define RPL-JP 4)
(define RPL-PIO2 (list 1.57079625129699707031e+00 7.54978941586159635335e-08 5.39030252995776476554e-15 3.28200341580791294123e-22
  1.27065575308067607349e-29))
(define (rp-len xs) (if (%null? xs) 0 (%add 1 (rp-len (%cdr xs)))))
(define (rpl-max0 v) (if (%lt v 0) 0 v))
(define (rpl-f-at jv jx t) (let ((idx (+ (- jv jx) t))) (if (< idx 0) 0.0 (%i2f (lref IPIO2 idx)))))
(define (rpl-fill! f jv jx t1 t2) (if (< t2 t1) f (begin (%store f t1 (rpl-f-at jv jx t1)) (rpl-fill! f jv jx (+ t1 1) t2))))
(define (rpl-dot-go xs f base j jx acc) (if (< jx j) acc (rpl-dot-go (%cdr xs) f base (+ j 1) jx (%fadd acc (%fmul (%car xs) (%load f
  (- base j)))))))
(define (rpl-dot xs f jx i) (rpl-dot-go xs f (+ jx i) 0 jx 0.0))
(define (rpl-q! q xs f jx t1 t2) (if (< t2 t1) q (begin (%store q t1 (rpl-dot xs f jx t1)) (rpl-q! q xs f jx (+ t1 1) t2))))
(define (rpl-extend q f xs jx jv t t2)   ; f[jx+t] = 2/pi chunk, q[t] = its product, for t..t2
(if (< t2 t) q (begin (%store f (+ jx t) (%i2f (lref IPIO2 (+ jv t)))) (%store q t (rpl-dot xs f jx t)) (rpl-extend q f xs jx jv
  (+ t 1) t2))))
; iq[jz-j] = 24-bit digits of q from the top; returns the remaining value
(define (rpl-distill-go q iq jz j z) (if (< j 1) z (let ((fw (%i2f (%f2i (%fmul z 5.9604644775390625e-08))))) (%store iq (- jz j)
  (%f2i (%fsub z (%fmul TWO24 fw)))) (rpl-distill-go q iq jz (- j 1) (%fadd (%load q (- j 1)) fw)))))
(define (rpl-top iq jz q0 z)   ; (list n-extra ih): the bits below the point decide the rounding
(cond ((< 0 q0) (let* ((top (%load iq (- jz 1))) (i (%shr top (- 24 q0)))) (%store iq (- jz 1) (%sub top (%shl i (- 24 q0))))
  (list i (%shr (%load iq (- jz 1)) (- 23 q0))))) ((= q0 0) (list 0 (%shr (%load iq (- jz 1)) 23))) (else (list 0 (if (%flt z 0.5)
  0 2)))))
(define (rpl-complement-go iq jz i carry)   ; 1 - q over the digits, returns the final borrow
(cond ((<= jz i) carry) ((= carry 0) (let ((j (%load iq i))) (if (= j 0) (rpl-complement-go iq jz (+ i 1) 0) (begin (%store iq i
  (%sub 0x1000000 j)) (rpl-complement-go iq jz (+ i 1) 1))))) (else (begin (%store iq i (%sub 0xffffff (%load iq i)))
  (rpl-complement-go iq jz (+ i 1) carry)))))
(define (rpl-mask iq jz q0) (cond ((= q0 1) (%store iq (- jz 1) (%and (%load iq (- jz 1)) 0x7fffff))) ((= q0 2) (%store iq (- jz
  1) (%and (%load iq (- jz 1)) 0x3fffff))) (else 0)))
(define (rpl-round-z z ih carry q0) (if (= ih 2) (if (= carry 0) (%fsub 1.0 z) (%fsub (%fsub 1.0 z) (fscale 1.0 q0))) z))
(define (rpl-or-go iq i hi acc) (if (< hi i) acc (rpl-or-go iq i (- hi 1) (%or acc (%load iq hi)))))
(define (rpl-kfind iq k) (if (= (%load iq (- RPL-JK k)) 0) (rpl-kfind iq (+ k 1)) k))
; the recompute loop of musl: returns (list n ih z jz) with the digits in iq
(define (rpl-settle q f iq xs jx jv q0 jz) (let* ((z1 (fscale (rpl-distill-go q iq jz jz (%load q jz)) q0)) (z2 (%fsub z1 (%fmul
  8.0 (ffloor (%fmul z1 0.125))))) (n0 (%f2i z2)) (z3 (%fsub z2 (%i2f n0))) (top (rpl-top iq jz q0 z3)) (n1 (+ n0 (lref top 0))))
  (if (< 0 (lref top 1)) (let* ((carry (rpl-complement-go iq jz 0 0)) (zz (begin (rpl-mask iq jz q0) (rpl-round-z z3 (lref top 1)
  carry q0)))) (rpl-check q f iq xs jx jv q0 jz (+ n1 1) (lref top 1) zz)) (rpl-check q f iq xs jx jv q0 jz n1 (lref top 1) z3))))
(define (rpl-check q f iq xs jx jv q0 jz n ih z) (if (if (%feq z 0.0) (%eq (rpl-or-go iq RPL-JK (- jz 1) 0) 0) #f) (let* ((k
  (rpl-kfind iq 1)) (jz2 (+ jz k))) (rpl-settle (rpl-extend q f xs jx jv (+ jz 1) jz2) f iq xs jx jv q0 jz2)) (list n ih z jz)))
; chop the zero digits (or split z into two digits): (list jz q0)
(define (rpl-trim iq jz q0) (if (%eq (%load iq jz) 0) (rpl-trim iq (- jz 1) (- q0 24)) (list jz q0)))
(define (rpl-chop iq jz q0 z) (if (%feq z 0.0) (rpl-trim iq (- jz 1) (- q0 24)) (let ((zz (fscale z (- 0 q0)))) (if (%flt zz
  TWO24) (begin (%store iq jz (%f2i zz)) (list jz q0)) (let ((fw (%i2f (%f2i (%fmul zz 5.9604644775390625e-08))))) (%store iq jz
  (%f2i (%fsub zz (%fmul TWO24 fw)))) (%store iq (+ jz 1) (%f2i fw)) (list (+ jz 1) (+ q0 24)))))))
(define (rpl-qfill q iq jz q0 i)   ; q[i] = digit * 2^(q0 - 24 (jz - i))
(if (< i 0) q (begin (%store q i (%fmul (fscale 1.0 (- q0 (* 24 (- jz i)))) (%i2f (%load iq i)))) (rpl-qfill q iq jz q0 (- i
  1)))))
(define (rpl-fq-sum q i kmax k acc) (if (< kmax k) acc (rpl-fq-sum q i kmax (+ k 1) (%fadd acc (%fmul (lref RPL-PIO2 k) (%load q
  (+ i k)))))))
(define (rpl-fq q fq jz i)   ; fq[jz-i] = sum_k PIO2[k] q[i+k] over k <= min(jp, jz-i)
(if (< i 0) fq (let ((kmax (if (< (- jz i) RPL-JP) (- jz i) RPL-JP))) (%store fq (- jz i) (rpl-fq-sum q i kmax 0 0.0)) (rpl-fq q
  fq jz (- i 1)))))
(define (rpl-sumdown fq i acc) (if (< i 0) acc (rpl-sumdown fq (- i 1) (%fadd acc (%load fq i)))))
(define (rpl-sumup fq i jz acc) (if (< jz i) acc (rpl-sumup fq (+ i 1) jz (%fadd acc (%load fq i)))))
(define (rpl-sgn ih v) (if (= ih 0) v (fneg v)))
(define (rpl-large xs e0)   ; (list n y0 y1), n in 0..7
(let* ((jx (- (rp-len xs) 1)) (jv (rpl-max0 (/ (- e0 3) 24))) (q0 (- e0 (* 24 (+ jv 1)))) (f (rpl-fill! (%alloc RPL-N) jv jx 0 (+
  jx RPL-JK))) (q (rpl-q! (%alloc RPL-N) xs f jx 0 RPL-JK)) (iq (%alloc RPL-N)) (s (rpl-settle q f iq xs jx jv q0 RPL-JK)) (ch
  (rpl-chop iq (lref s 3) q0 (lref s 2))) (jz (lref ch 0)) (q0c (lref ch 1)) (ih (lref s 1)) (q2 (rpl-qfill q iq jz q0c jz)) (fq
  (rpl-fq q2 (%alloc RPL-N) jz jz)) (fw (rpl-sumdown fq jz 0.0)) (rest (rpl-sumup fq 1 jz (%fsub (%load fq 0) fw)))) (list (%and
  (lref s 0) 7) (rpl-sgn ih fw) (rpl-sgn ih rest))))

; ---- asin, acos, atan, atan2 (fdlibm e_asin, e_acos, s_atan, e_atan2)
(define PIO2-HI 1.57079632679489655800e+00) (define PIO2-LO 6.12323399573676603587e-17)
(define TINY120 (%bitsf 0x3870000000000000)) (define PI-HI 3.1415926535897931160e+00) (define PI-LO 1.2246467991473531772e-16)
(define ASIN-P (list 1.66666666666666657415e-01 -3.25565818622400915405e-01 2.01212532134862925881e-01 -4.00555345006794114027e-02
  7.91534994289814532176e-04 3.47933107596021167570e-05))
(define ASIN-Q (list -2.40339491173441421878e+00 2.02094576023350569471e+00 -6.88283971605453293030e-01
  7.70381505559019352791e-02))
(define (asin-r z) (%fdiv (%fmul z (poly z ASIN-P)) (%fadd 1.0 (%fmul z (poly z ASIN-Q)))))
(define (asin-big x ix)   ; 0.5 <= |x| < 1
(let* ((z (%fmul (%fsub 1.0 (fabs x)) 0.5)) (s (%fsqrt z)) (r (asin-r z)) (y (if (%le 0x3fef3333 ix) (%fsub PIO2-HI (%fsub (%fmul
  2.0 (%fadd s (%fmul s r))) PIO2-LO)) (let* ((f (zero-lo s)) (c (%fdiv (%fsub z (%fmul f f)) (%fadd s f)))) (%fsub (%fmul 0.5
  PIO2-HI) (%fsub (%fsub (%fmul (%fmul 2.0 s) r) (%fsub PIO2-LO (%fmul 2.0 c))) (%fsub (%fmul 0.5 PIO2-HI) (%fmul 2.0 f))))))))
  (if (neg-bit? x) (fneg y) y)))
(define (m-asin x) (let ((ix (ahi x))) (cond ((fnan? x) x) ((%le 0x3ff00000 ix) (if (%eq (%or (%sub ix 0x3ff00000) (lo32 x)) 0)
  (%fadd (%fmul x PIO2-HI) TINY120) (m-nan))) ((%lt ix 0x3fe00000) (if (if (%le 0x00100000 ix) (%lt ix 0x3e500000) #f) x (%fadd x
  (%fmul x (asin-r (%fmul x x)))))) (else (asin-big x ix)))))
(define (m-acos x) (let* ((ix (ahi x)) (xneg (neg-bit? x)) (z (%fmul (%fadd 1.0 x) 0.5)) (zn (%fmul (%fsub 1.0 x) 0.5))) (cond
  ((fnan? x) x) ((%le 0x3ff00000 ix) (cond ((not-zero? (%or (%sub ix 0x3ff00000) (lo32 x))) (m-nan)) (xneg (%fadd (%fmul 2.0
  PIO2-HI) TINY120)) (else 0.0))) ((%lt ix 0x3fe00000) (if (%le ix 0x3c600000) (%fadd PIO2-HI TINY120) (%fsub PIO2-HI (%fsub x
  (%fsub PIO2-LO (%fmul x (asin-r (%fmul x x)))))))) (xneg (let* ((s (%fsqrt z)) (w (%fsub (%fmul (asin-r z) s) PIO2-LO))) (%fmul
  2.0 (%fsub PIO2-HI (%fadd s w))))) (else (let* ((s (%fsqrt zn)) (df (zero-lo s)) (c (%fdiv (%fsub zn (%fmul df df)) (%fadd s
  df))) (w (%fadd (%fmul (asin-r zn) s) c))) (%fmul 2.0 (%fadd df w)))))))
(define ATAN-HI (list 4.63647609000806093515e-01 7.85398163397448278999e-01 9.82793723247329054082e-01
  1.57079632679489655800e+00))
(define ATAN-LO (list 2.26987774529616870924e-17 3.06161699786838301793e-17 1.39033110312309984516e-17
  6.12323399573676603587e-17))
(define AT-EVEN (list 3.33333333333329318027e-01 1.42857142725034663711e-01 9.09088713343650656196e-02 6.66107313738753120669e-02
  4.97687799461593236017e-02 1.62858201153657823623e-02))
(define AT-ODD (list -1.99999999998764832476e-01 -1.11111104054623557880e-01 -7.69187620504482999495e-02
  -5.83357013379057348645e-02 -3.65315727442169155270e-02))
(define (atan-reduce ax ix)   ; (list id x'): the interval of |x| (ix: its high word) and the argument
(cond ((%lt ix 0x3fdc0000) (list -1 ax)) ((%lt ix 0x3ff30000) (if (%lt ix 0x3fe60000) (list 0 (%fdiv (%fsub (%fmul 2.0 ax) 1.0)
  (%fadd 2.0 ax))) (list 1 (%fdiv (%fsub ax 1.0) (%fadd ax 1.0))))) ((%lt ix 0x40038000) (list 2 (%fdiv (%fsub ax 1.5) (%fadd 1.0
  (%fmul 1.5 ax))))) (else (list 3 (%fdiv -1.0 ax)))))
(define (m-atan x) (let* ((ix (ahi x)) (ax (fabs x)) (sg (neg-bit? x))) (cond ((fnan? x) x) ((%le 0x44100000 ix) (let ((z (%fadd
  (lref ATAN-HI 3) TINY120))) (if sg (fneg z) z))) ((%lt ix 0x3e400000) x) (else (let* ((r (atan-reduce ax ix)) (id (lref r 0))
  (xx (if (< id 0) x (lref r 1))) (z (%fmul xx xx)) (w (%fmul z z)) (s12 (%fadd (%fmul z (poly w AT-EVEN)) (%fmul w (poly w
  AT-ODD))))) (cond ((< id 0) (%fsub xx (%fmul xx s12))) (else (let ((zz (%fsub (lref ATAN-HI id) (%fsub (%fsub (%fmul xx s12)
  (lref ATAN-LO id)) xx)))) (if sg (fneg zz) zz)))))))))
(define (atan2-half m) (if (%eq (%and m 1) 0) (%fdiv PI-HI 2.0) (%fdiv (fneg PI-HI) 2.0)))
(define (atan2-inf m) (cond ((%eq m 0) (%fdiv PI-HI 4.0)) ((%eq m 1) (%fdiv (fneg PI-HI) 4.0)) ((%eq m 2) (%fdiv (%fmul 3.0 PI-HI)
  4.0)) (else (%fdiv (%fmul -3.0 PI-HI) 4.0))))
(define (atan2-combine m z) (cond ((%eq m 0) z) ((%eq m 1) (fneg z)) ((%eq m 2) (%fsub PI-HI (%fsub z PI-LO))) (else (%fsub (%fsub
  z PI-LO) PI-HI))))
(define (m-atan2 y x) (let* ((ix (hiw x)) (iy (hiw y)) (m (%or (%and (%shr iy 31) 1) (%and (%shr ix 30) 2))) (ax (ahi x)) (ay (ahi
  y))) (cond ((or (fnan? x) (fnan? y)) (%fadd x y)) ((%eq (%or (%sub ix 0x3ff00000) (lo32 x)) 0) (m-atan y)) ((%eq (%or ay (lo32
  y)) 0) (cond ((%le m 1) y) ((%eq m 2) PI-HI) (else (fneg PI-HI)))) ((%eq (%or ax (lo32 x)) 0) (atan2-half m)) ((%eq ax
  0x7ff00000) (if (%eq ay 0x7ff00000) (atan2-inf m) (cond ((%eq m 0) 0.0) ((%eq m 1) -0.0) ((%eq m 2) PI-HI) (else (fneg
  PI-HI))))) ((%lt (%add ax 0x4000000) ay) (atan2-half m)) ((%eq ay 0x7ff00000) (atan2-half m)) (else (let ((z (if (if (%eq (%and
  m 2) 0) #f (%lt (%add ay 0x4000000) ax)) 0.0 (m-atan (fabs (%fdiv y x)))))) (atan2-combine m z))))))

; ---- sinh, cosh, tanh, asinh, acosh, atanh (fdlibm, through expm1, exp and log1p)
(define LN2-FULL 0.693147180559945309417232121458176568)
(define KLN2 (%bitsf 0x40962066151add8b))   ; k ln2 with k = 2043
(define (expo2 x) (%fmul (%fmul (m-exp (%fsub x KLN2)) (fpow2 1021)) (fpow2 1021)))   ; exp(x) / 2 for large x
(define (m-sinh x) (let* ((ax (fabs x)) (w (hiw ax)) (h (if (neg-bit? x) -0.5 0.5))) (cond ((%le 0x40862e42 w) (%fmul (%fmul 2.0
  h) (expo2 ax))) ((%lt w 0x3e600000) x) (else (let ((t (m-expm1 ax))) (if (%lt w 0x3ff00000) (%fmul h (%fsub (%fmul 2.0 t) (%fdiv
  (%fmul t t) (%fadd t 1.0)))) (%fmul h (%fadd t (%fdiv t (%fadd t 1.0))))))))))
(define (m-cosh x0) (let* ((x (fabs x0)) (w (hiw x))) (cond ((%lt w 0x3fe62e42) (if (%lt w 0x3e600000) (%fadd 1.0 (%fmul 0.5
  (%fmul x x))) (let ((t (m-expm1 x))) (%fadd 1.0 (%fdiv (%fmul t t) (%fmul 2.0 (%fadd 1.0 t))))))) ((%lt w 0x40862e42) (let ((t
  (m-exp x))) (%fmul 0.5 (%fadd t (%fdiv 1.0 t))))) (else (expo2 x)))))
; num/(t+2) with the rounding of t+2 and of the quotient corrected (Dekker product): tanh's last step
(define (split-hi a) (let ((c (%fmul 134217729.0 a))) (%fsub c (%fsub c a))))
(define (two-prod-err a b p)
  (let* ((ah (split-hi a)) (al (%fsub a ah)) (bh (split-hi b)) (bl (%fsub b bh)))
    (%fadd (%fadd (%fadd (%fsub (%fmul ah bh) p) (%fmul ah bl)) (%fmul al bh)) (%fmul al bl))))
(define (dd-div num t)
  (let* ((s (%fadd t 2.0)) (bb (%fsub s t)) (e (%fadd (%fsub t (%fsub s bb)) (%fsub 2.0 bb)))
         (q (%fdiv num s)) (p (%fmul q s)) (r (%fsub (%fsub (%fsub num p) (two-prod-err q s p)) (%fmul q e))))
    (%fadd q (%fdiv r s))))
(define (m-tanh x)
  (let* ((ax (fabs x)) (w (hiw ax))
         (t (cond ((%lt 0x40340000 w) (%fsub 1.0 (%fdiv 0.0 ax)))
                  ((%lt 0x3fe193ea w) (%fsub 1.0 (dd-div 2.0 (m-expm1 (%fmul 2.0 ax)))))
                  ((%lt 0x3fd058ae w) (let ((e (m-expm1 (%fmul 2.0 ax)))) (dd-div e e)))
                  ((%le 0x00100000 w) (let ((e (m-expm1 (%fmul -2.0 ax)))) (dd-div (fneg e) e)))
                  (else ax))))
    (if (neg-bit? x) (fneg t) t)))
(define (m-asinh x) (let* ((e (%and (%shr (%fbits x) 52) 0x7ff)) (ax (fabs x)) (s (%fsqrt (%fadd (%fmul ax ax) 1.0))) (r (cond
  ((%le 1049 e) (%fadd (m-log ax) LN2-FULL)) ((%le 1024 e) (m-log (%fadd (%fmul 2.0 ax) (%fdiv 1.0 (%fadd s ax))))) ((%le 997 e)
  (m-log1p (%fadd ax (%fdiv (%fmul ax ax) (%fadd s 1.0))))) (else ax)))) (if (neg-bit? x) (fneg r) r)))
(define (m-acosh x) (let ((e (%and (%shr (%fbits x) 52) 0x7ff))) (cond ((%lt e 1024) (let ((d (%fsub x 1.0))) (m-log1p (%fadd d
  (%fsqrt (%fadd (%fmul d d) (%fmul 2.0 d))))))) ((%lt e 1049) (m-log (%fsub (%fmul 2.0 x) (%fdiv 1.0 (%fadd x (%fsqrt (%fsub
  (%fmul x x) 1.0))))))) (else (%fadd (m-log x) LN2-FULL)))))
(define (m-atanh x) (let* ((e (%and (%shr (%fbits x) 52) 0x7ff)) (ax (fabs x)) (y (cond ((%le 1022 e) (%fmul 0.5 (m-log1p (%fmul
  2.0 (%fdiv ax (%fsub 1.0 ax)))))) ((%le 991 e) (%fmul 0.5 (m-log1p (%fadd (%fmul 2.0 ax) (%fdiv (%fmul (%fmul 2.0 ax) ax) (%fsub
  1.0 ax)))))) (else ax)))) (if (neg-bit? x) (fneg y) y)))

; ---- cbrt (FreeBSD s_cbrt.c: bit-trick seed, polynomial, one Newton step), hypot (musl), fmod, rint
(define CBRT-B1 715094163) (define CBRT-B2 696219795)
(define CBRT-P (list 1.87595182427177009643 -1.88497979543377169875 1.621429720105354466140))
(define CBRT-Q (list -0.758397934778766047437 0.145996192886612446982))
(define (cbrt-seed x sign hx) (if (%lt hx 0x00100000) (words (%or sign (%add (%div (%and (hiw (%fmul TWO54 x)) 0x7fffffff) 3)
  CBRT-B2)) 0) (words (%or sign (%add (%div hx 3) CBRT-B1)) 0)))
(define (cbrt-go x t) (let* ((r (%fmul (%fmul t t) (%fdiv t x))) (t1 (%fmul t (%fadd (poly r CBRT-P) (%fmul (%fmul (%fmul r r) r)
  (poly r CBRT-Q))))) (t2 (%bitsf (%and (%add (%fbits t1) 0x80000000) -1073741824))) (s (%fmul t2 t2)) (r2 (%fdiv x s)) (w (%fadd
  t2 t2)) (r3 (%fdiv (%fsub r2 t2) (%fadd w r2)))) (%fadd t2 (%fmul t2 r3))))
(define (m-cbrt x) (let* ((hx0 (hiw x)) (sign (%and hx0 0x80000000)) (hx (%and hx0 0x7fffffff))) (cond ((%le 0x7ff00000 hx) (%fadd
  x x)) ((if (%lt hx 0x00100000) (%eq (%or hx (lo32 x)) 0) #f) x) (else (cbrt-go x (cbrt-seed x sign hx))))))
(define HYP-SPLIT 134217729.0)   ; 2^27 + 1
(define (hyp-sq x)   ; x*x = hi + lo exactly (Dekker split)
(let* ((xc (%fmul x HYP-SPLIT)) (xh (%fadd (%fsub x xc) xc)) (xl (%fsub x xh)) (hi (%fmul x x)) (lo (%fadd (%fadd (%fsub (%fmul xh
  xh) hi) (%fmul (%fmul 2.0 xh) xl)) (%fmul xl xl)))) (list hi lo)))
(define (hypot-scaled x y ex ey)   ; scale by 2^+-700 when the exponents are far apart, then sqrt
(let* ((k (cond ((< (+ 0x3ff 510) ex) 1) ((< ey (- 0x3ff 450)) -1) (else 0))) (z (cond ((= k 1) (%bitsf 0x6bb0000000000000)) ((= k
  -1) (%bitsf 0x1430000000000000)) (else 1.0))) (s (cond ((= k 1) (%bitsf 0x1430000000000000)) ((= k -1) (%bitsf
  0x6bb0000000000000)) (else 1.0))) (a (hyp-sq (%fmul x s))) (b (hyp-sq (%fmul y s)))) (%fmul z (%fsqrt (%fadd (%fadd (%fadd (lref
  b 1) (lref a 1)) (lref b 0)) (lref a 0))))))
(define (m-hypot x0 y0) (let* ((ux (%and (%fbits x0) MAG-MASK)) (uy (%and (%fbits y0) MAG-MASK)) (big (%lt ux uy)) (ua (if big uy
  ux)) (ub (if big ux uy)) (x (%bitsf ua)) (y (%bitsf ub)) (ex (%shr ua 52)) (ey (%shr ub 52))) (cond ((= ey 0x7ff) y) ((or (= ex
  0x7ff) (= ub 0)) x) ((< 64 (- ex ey)) (%fadd x y)) (else (hypot-scaled x y ex ey)))))
; fmod: x = mx 2^ex, y = my 2^ey: the remainder is ((mx mod my) 2^(ex-ey) mod my) 2^ey, exact in integers
(define (mod-shl r d my)   ; (r * 2^d) mod my, 9 bits of shift at a time
(if (< d 1) r (let ((s (if (< d 9) d 9))) (mod-shl (%rem (%shl r s) my) (- d s) my))))
(define (fmod-finite x y) (let* ((mx (fdecompose x)) (my (fdecompose y)) (ey (%cdr my)) (r (mod-shl (%rem (%car mx) (%car my)) (-
  (%cdr mx) ey) (%car my))) (v (fscale (%i2f r) ey))) (if (neg-bit? x) (fneg v) v)))
(define (m-fmod x y) (cond ((or (fnan? x) (fnan? y)) (%fadd x y)) ((or (finf? x) (%feq y 0.0)) (m-nan)) ((finf? y) x) ((%flt (fabs
  x) (fabs y)) x) (else (fmod-finite x y))))
; rint: nearest integer, ties to even, the sign of a zero result follows x
(define (m-round-half-even x) (if (fintegral? x) x (let* ((f (ffloor x)) (d (%fsub x f)) (r (cond ((%flt d 0.5) f) ((%flt 0.5 d)
  (%fadd f 1.0)) ((%eq (%and (%f2i f) 1) 0) f) (else (%fadd f 1.0))))) (if (if (%feq r 0.0) (neg-bit? x) #f) FNEG0 r))))

