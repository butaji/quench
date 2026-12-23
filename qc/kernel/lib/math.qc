(data Rem (Rem (n int) (y0 float) (y1 float)))
(data Frac (Frac (hi float) (lo float)))
(data Dist (Dist (words (seq int)) (zf float)))
(data Top (Top (iq (seq int)) (part int) (ih int)))
(data Comp (Comp (iq (seq int)) (carry int)))
(data Chop (Chop (iq (seq int)) (jz int) (q0 int)))
(define (at0 r) (%car r))
(define (at1 r) (%car (%cdr r)))
(define (at2 r) (%car (%cdr (%cdr r))))
(define (at3 r) (%car (%cdr (%cdr (%cdr r)))))
(define MAG-MASK 9223372036854775807) (define HI-ONLY -4294967296) (define TWO54 18014398509481984.0) (define TWO24 16777216.0)
(define (hiw x) (%and (%shr (%fbits x) 32) 0xffffffff))
(define (ahi x) (%and (hiw x) 0x7fffffff))
(define (lo32 x) (%and (%fbits x) 0xffffffff))
(define (words hi lo) (%bitsf (%or (%shl hi 32) lo)))
(define (zero-lo x) (%bitsf (%and (%fbits x) HI-ONLY)))
(define (set-hi x hi) (words hi (lo32 x)))
(define (neg-bit? x) (%lt (%fbits x) 0))
(define (poly t cs) (let ((r (%cdr cs))) (if (%null? r) (%car cs) (%fadd (%car cs) (%fmul t (poly t r))))))
(define (m-nan) (%fdiv 0.0 0.0))

(define EXP-OVER 7.09782712893383973096e+02) (define EXP-UNDER -7.45133219101941108420e+02)
(define LN2HI 6.93147180369123816490e-01) (define LN2LO 1.90821492927058770002e-10)
(define INVLN2 1.44269504088896338700e+00)
(define EXP-C (list 1.66666666666666657415e-01 -2.77777777770155933842e-03 6.61375632143793436117e-05 -1.65339022054652515390e-06
  4.13813679705723846039e-08))
(define (exp-k x) (if (%lt (ahi x) 0x3ff0a2b2) (if (neg-bit? x) -1 1) (f->int (%fadd (%fmul INVLN2 x) (if (neg-bit? x) -0.5 0.5)))))
(define (exp-reduce x k) (let* ((t (%i2f k)) (hi (%fsub x (%fmul t LN2HI))) (lo (%fmul t LN2LO))) (list hi lo (%fsub hi lo))))
(define (exp-c x) (let ((t (%fmul x x))) (%fsub x (%fmul t (poly t EXP-C)))))
(define (exp-small x) (let ((c (exp-c x))) (%fsub 1.0 (%fsub (%fdiv (%fmul x c) (%fsub c 2.0)) x))))
(define (exp-scaled x k) (let* ((r (exp-reduce x k)) (xr (at2 r)) (c (exp-c xr)) (inner (%fsub (%fsub (at1 r) (%fdiv (%fmul xr c) (%fsub 2.0 c)))
  (at0 r)))) (fscale (%fsub 1.0 inner) k)))
(define (m-exp x) (cond ((fnan? x) x) ((finf? x) (if (neg-bit? x) 0.0 x)) ((%flt EXP-OVER x) FINF) ((%flt x EXP-UNDER) 0.0) ((%lt
  (ahi x) 0x3e300000) (%fadd 1.0 x)) ((%le (ahi x) 0x3fd62e42) (exp-small x)) (else (exp-scaled x (exp-k x)))))

(define EXPM1-Q (list -3.33333333333331316428e-02 1.58730158725481460165e-03 -7.93650757867487942473e-05
  4.00821782732936239552e-06 -2.01099218183624371326e-07))
(define (expm1-k x) (if (%lt 0x3fd62e42 (ahi x)) (exp-k x) 0))
(define (expm1-reduce x k)
(if (%eq k 0) (list x 0.0) (let* ((r (exp-reduce x k)) (xr (at2 r))) (list xr (%fsub (%fsub (at0 r) xr) (at1 r))))))
(define (expm1-scaled x k e)
(cond ((%eq k -1) (%fsub (%fmul 0.5 (%fsub x e)) 0.5)) ((%eq k 1) (if (%flt x -0.25) (%fmul -2.0 (%fsub e (%fadd x 0.5))) (%fadd
  1.0 (%fmul 2.0 (%fsub x e))))) ((if (%lt k 0) #t (%lt 56 k)) (%fsub (fscale (%fadd (%fsub x e) 1.0) k) 1.0)) ((%lt k 20) (fscale
  (%fadd (%fsub x e) (%fsub 1.0 (fpow2 (%sub 0 k)))) k)) (else (fscale (%fadd (%fsub x (%fadd e (fpow2 (%sub 0 k)))) 1.0) k))))
(define (expm1-core x) (let* ((k (expm1-k x)) (r (expm1-reduce x k)) (xr (at0 r)) (c (at1 r)) (hfx (%fmul 0.5 xr)) (hxs (%fmul
  xr hfx)) (r1 (%fadd 1.0 (%fmul hxs (poly hxs EXPM1-Q)))) (t (%fsub 3.0 (%fmul r1 hfx))) (e (%fmul hxs (%fdiv (%fsub r1 t) (%fsub
  6.0 (%fmul xr t)))))) (if (%eq k 0) (%fsub xr (%fsub (%fmul xr e) hxs)) (expm1-scaled xr k (%fsub (%fsub (%fmul xr (%fsub e c))
  c) hxs)))))
(define (m-expm1 x) (cond ((fnan? x) x) ((%le 0x4043687a (ahi x)) (cond ((neg-bit? x) -1.0) ((%flt EXP-OVER x) FINF) (else
  (expm1-core x)))) ((%lt (ahi x) 0x3c900000) x) (else (expm1-core x))))

(define LG-ODD (list 6.666666666666735130e-01 2.857142874366239149e-01 1.818357216161805012e-01 1.479819860511658591e-01))
(define LG-EVEN (list 3.999999999940941908e-01 2.222219843214978396e-01 1.531383769920937332e-01))
(define (lg-R s) (let* ((z (%fmul s s)) (w (%fmul z z))) (%fadd (%fmul z (poly w LG-ODD)) (%fmul w (poly w LG-EVEN)))))
(define (log-parts x) (let* ((sub (%lt (hiw x) 0x00100000)) (x1 (if sub (%fmul x TWO54) x)) (hx (%add (hiw x1) (%sub 0x3ff00000
  0x3fe6a09e))) (k (%add (if sub -54 0) (%sub (%shr hx 20) 1023))) (f (%fsub (set-hi x1 (%add (%and hx 0xfffff) 0x3fe6a09e)) 1.0))
  (hfsq (%fmul (%fmul 0.5 f) f)) (s (%fdiv f (%fadd 2.0 f))) (r (lg-R s)) (hi (zero-lo (%fsub f hfsq)))) (list k hi (%fadd (%fsub
  (%fsub f hi) hfsq) (%fmul s (%fadd hfsq r))))))
(define (log-combine p k) (let* ((dk (%i2f (at0 p))) (hi (at1 p)) (lo (at2 p)) (ivhi (at0 k)) (ivlo (at1 k)) (y
  (%fmul dk (at2 k))) (vhi (%fmul hi ivhi)) (vlo (%fadd (%fadd (%fmul dk (at3 k)) (%fmul (%fadd lo hi) ivlo)) (%fmul lo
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

(define (log1p-split x) (if (if (neg-bit? x) (%le (hiw x) 0xbfd2bec4) (%lt (hiw x) 0x3fda827a)) (list 0 x 0.0) (let* ((u (%fadd
  1.0 x)) (uh (%add (hiw u) (%sub 0x3ff00000 0x3fe6a09e))) (k (%sub (%shr uh 20) 1023)) (c (if (%lt k 54) (%fdiv (if (%le 2 k)
  (%fsub 1.0 (%fsub u x)) (%fsub x (%fsub u 1.0))) u) 0.0)) (f (%fsub (set-hi u (%add (%and uh 0xfffff) 0x3fe6a09e)) 1.0))) (list
  k f c))))
(define (log1p-core r) (let* ((k (at0 r)) (f (at1 r)) (c (at2 r)) (dk (%i2f k)) (hfsq (%fmul (%fmul 0.5 f) f)) (s (%fdiv
  f (%fadd 2.0 f))) (rr (lg-R s))) (%fadd (%fadd (%fsub (%fadd (%fmul s (%fadd hfsq rr)) (%fadd (%fmul dk LN2LO) c)) hfsq) f)
  (%fmul dk LN2HI))))
(define (m-log1p x) (cond ((fnan? x) x) ((%le 0xbff00000 (hiw x)) (if (%feq x -1.0) (%fdiv -1.0 0.0) (m-nan))) ((finf? x) x) ((%lt
  (ahi x) 0x3ca00000) x) (else (log1p-core (log1p-split x)))))

(define TWO53 9007199254740992.0)
(define (pow-bp k) (if (%eq k 0) 1.0 1.5))
(define (pow-dph k) (if (%eq k 0) 0.0 5.84962487220764160156e-01))
(define (pow-dpl k) (if (%eq k 0) 0.0 1.35003920212974897128e-08))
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
(define (pow-yisint x y) (let* ((iy (ahi y)) (ly (lo32 y)) (k (%sub (%shr iy 20) 1023))) (cond ((%le 0 (%fbits x)) 0) ((%le
  0x43400000 iy) 2) ((%lt iy 0x3ff00000) 0) ((%lt 20 k) (pow-even-or-odd ly (%sub 52 k) ly)) ((%eq ly 0) (pow-even-or-odd iy (%sub
  20 k) iy)) (else 0))))
(define (pow-even-or-odd v s w) (let ((j (%shr v s))) (if (%eq (%shl j s) w) (%sub 2 (%and j 1)) 0)))
(define (pow-sign x yi) (if (if (neg-bit? x) (%eq yi 1) #f) -1.0 1.0))
(define (pow-inf-y x y ix) (cond ((%eq ix 0x3ff00000) 1.0) ((%le 0x3ff00000 ix) (if (neg-bit? y) 0.0 y)) (else (if (neg-bit? y)
  (fneg y) 0.0))))
(define (pow-axis-val x yneg yi) (let* ((z (let ((a (fabs x))) (if yneg (%fdiv 1.0 a) a)))) (cond ((%le 0 (%fbits x)) z) ((if (%eq
  (ahi x) 0x3ff00000) (%eq yi 0) #f) (m-nan)) ((%eq yi 1) (fneg z)) (else z))))
(define (pow-huge x y ix iy sg)
  (let ((yneg (neg-bit? y))) (if (%lt 0x43f00000 iy) (pow-huge-big ix yneg) (pow-huge-small ix yneg sg))))
(define (pow-huge-big ix yneg) (cond ((%le ix 0x3fefffff) (if yneg FINF 0.0)) ((%le 0x3ff00000 ix) (if yneg 0.0 FINF)) (else #f)))
(define (pow-huge-small ix yneg sg) (cond ((%lt ix 0x3fefffff) (%fmul sg (if yneg FINF 0.0))) ((%lt 0x3ff00000 ix) (%fmul sg (if yneg 0.0 FINF))) (else #f)))
(define (pow-special x y) (cond ((%feq y 0.0) 1.0) ((%feq x 1.0) 1.0) ((or (fnan? x) (fnan? y)) (%fadd x y)) (else (pow-special-rest x y))))
(define (pow-special-rest x y)
  (let ((yi (pow-yisint x y)))
    (cond ((pow-yexact? x y) (pow-yexact x y))
          ((pow-xexact? x) (pow-axis-val x (neg-bit? y) yi))
          ((and (neg-bit? x) (%eq yi 0)) (m-nan))
          ((%lt 0x41e00000 (ahi y)) (pow-huge x y (ahi x) (ahi y) (pow-sign x yi)))
          (else #f))))
(define (pow-yexact? x y)
  (let ((hy (hiw y)) (iy (ahi y)))
    (and (%eq (lo32 y) 0)
         (or (%eq iy 0x7ff00000) (%eq iy 0x3ff00000) (%eq hy 0x40000000)
             (and (%eq hy 0x3fe00000) (%le 0 (%fbits x)))))))
(define (pow-yexact x y)
  (let ((hy (hiw y)) (iy (ahi y)))
    (cond ((%eq iy 0x7ff00000) (pow-inf-y x y (ahi x)))
          ((%eq iy 0x3ff00000) (if (neg-bit? y) (%fdiv 1.0 x) x))
          ((%eq hy 0x40000000) (%fmul x x))
          (else (%fsqrt x)))))
(define (pow-xexact? x)
  (let ((ix (ahi x)))
    (and (%eq (lo32 x) 0) (or (%eq ix 0x7ff00000) (%eq ix 0) (%eq ix 0x3ff00000)))))
(define (pow-near1 ax)
(let* ((t (%fsub ax 1.0)) (w (%fmul (%fmul t t) (%fsub 0.5 (%fmul t (%fsub 0.3333333333333333333333 (%fmul t 0.25)))))) (u (%fmul
  POW-IVLN2H t)) (v (%fsub (%fmul t POW-IVLN2L) (%fmul w POW-IVLN2))) (t1 (zero-lo (%fadd u v)))) (list t1 (%fsub v (%fsub t1
  u)))))
(define (pow-normal ax0 ix0) (let* ((sub (%lt ix0 0x00100000)) (ax1 (if sub (%fmul ax0 TWO53) ax0)) (ix1 (if sub (hiw ax1) ix0))
  (n1 (%add (if sub -53 0) (%sub (%shr ix1 20) 1023))) (j (%and ix1 0xfffff)) (ixn (%or j 0x3ff00000)) (k (if (%lt 0x3988e j) (if
  (%lt j 0xbb67a) 1 0) 0)) (n (if (%le 0xbb67a j) (%add n1 1) n1)) (ixk (if (%le 0xbb67a j) (%sub ixn 0x100000) ixn)) (ax (set-hi
  ax1 ixk)) (bp (pow-bp k)) (dh (pow-dph k)) (dl (pow-dpl k)) (u (%fsub ax bp)) (v (%fdiv 1.0 (%fadd ax bp))) (ss
  (%fmul u v)) (sh (zero-lo ss)) (th (words (%add (%add (%or (%shr ixk 1) 0x20000000) 0x80000) (%shl k 18)) 0)) (tl (%fsub ax
  (%fsub th bp))) (sl (%fmul v (%fsub (%fsub u (%fmul sh th)) (%fmul sh tl)))) (s2 (%fmul ss ss)) (r (%fadd (%fmul (%fmul s2 s2)
  (poly s2 POW-L)) (%fmul sl (%fadd sh ss)))) (s2h (%fmul sh sh)) (th2 (zero-lo (%fadd (%fadd 3.0 s2h) r))) (tl2 (%fsub r (%fsub
  (%fsub th2 3.0) s2h))) (u2 (%fmul sh th2)) (v2 (%fadd (%fmul sl th2) (%fmul tl2 ss))) (ph (zero-lo (%fadd u2 v2))) (pl (%fsub v2
  (%fsub ph u2))) (zh (%fmul POW-CPH ph)) (zl (%fadd (%fadd (%fmul POW-CPL ph) (%fmul pl POW-CP)) dl)) (t (%i2f n)) (t1 (zero-lo
  (%fadd (%fadd (%fadd zh zl) dh) t)))) (list t1 (%fsub zl (%fsub (%fsub (%fsub t1 t) dh) zh)))))
(define (pow-log2 ax ix huge) (if (if huge (%le 0x3fefffff ix) #f) (pow-near1 ax) (pow-normal ax ix)))
(define (pow-exp2 sg pl ph0 j) (let* ((i (%and j 0x7fffffff)) (k0 (%sub (%shr i 20) 1023)) (big (%lt 0x3fe00000 i)) (n0 (if big
  (%add j (%shr 0x00100000 (%add k0 1))) 0)) (k (if big (%sub (%shr (%and n0 0x7fffffff) 20) 1023) k0)) (tt (if big (words (%and
  n0 (%xor (%shr 0xfffff k) -1)) 0) 0.0)) (n (if big (let ((m (%shr (%or (%and n0 0xfffff) 0x100000) (%sub 20 k)))) (if (%lt j 0)
  (%sub 0 m) m)) 0)) (ph (%fsub ph0 tt)) (t (zero-lo (%fadd pl ph))) (u (%fmul t POW-LG2H)) (v (%fadd (%fmul (%fsub pl (%fsub t ph))
  POW-LG2) (%fmul t POW-LG2L))) (z (%fadd u v)) (w (%fsub v (%fsub z u))) (tz (%fmul z z)) (t1 (%fsub z (%fmul tz (poly tz
  POW-P)))) (r (%fsub (%fdiv (%fmul z t1) (%fsub t1 2.0)) (%fadd w (%fmul z w)))) (zz (%fsub 1.0 (%fsub r z))) (jj (%add (%shr
  (%fbits zz) 32) (%shl n 20)))) (%fmul sg (if (%le (%shr jj 20) 0) (fscale zz n) (set-hi zz jj)))))
(define (pow-scale sg pl ph) (let* ((z (%fadd pl ph)) (j (%shr (%fbits z) 32)) (i (lo32 z)) (rest (%fsub z ph))) (cond ((%le
  0x40900000 j) (cond ((not-zero? (%or (%sub j 0x40900000) i)) (%fmul sg FINF)) ((%flt rest (%fadd pl POW-OVT)) (%fmul sg FINF))
  (else (pow-exp2 sg pl ph j)))) ((%le 0x4090cc00 (%and j 0x7fffffff)) (cond ((not-zero? (%or (%sub (%and j 0xffffffff)
  0xc090cc00) i)) (%fmul sg 0.0)) ((%flt rest pl) (pow-exp2 sg pl ph j)) (else (%fmul sg 0.0)))) (else (pow-exp2 sg pl ph j)))))
(define (not-zero? v) (if (%eq v 0) 0 1))
(define (pow-general x y) (let* ((ax (fabs x)) (huge (%lt 0x41e00000 (ahi y))) (sg (pow-sign x (pow-yisint x y))) (t12 (pow-log2
  ax (ahi x) huge)) (t1 (at0 t12)) (t2 (at1 t12)) (yh (zero-lo y))) (pow-scale sg (%fadd (%fmul (%fsub y yh) t1) (%fmul y
  t2)) (%fmul yh t1))))
(define (m-pow x y) (let ((s (pow-special x y))) (if s s (pow-general x y))))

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
(define (m-sin x)
  (let ((ax (ahi x)))
    (cond ((%le ax 0x3fe921fb) (if (%lt ax 0x3e500000) x (k-sin x 0.0 0)))
          ((%le 0x7ff00000 ax) (m-nan))
          (else (match (rem-pio2 x)
                  ((Rem rn y0 y1)
                   (let ((n (%and rn 3)))
                     (cond ((%eq n 0) (k-sin y0 y1 1)) ((%eq n 1) (k-cos y0 y1)) ((%eq n 2) (fneg (k-sin y0 y1 1))) (else (fneg (k-cos y0 y1)))))))))))
(define (m-cos x)
  (let ((ax (ahi x)))
    (cond ((%le ax 0x3fe921fb) (if (%lt ax 0x3e46a09e) (if (%eq (f->int x) 0) 1.0 (k-cos x 0.0)) (k-cos x 0.0)))
          ((%le 0x7ff00000 ax) (m-nan))
          (else (match (rem-pio2 x)
                  ((Rem rn y0 y1)
                   (let ((n (%and rn 3)))
                     (cond ((%eq n 0) (k-cos y0 y1)) ((%eq n 1) (fneg (k-sin y0 y1 1))) ((%eq n 2) (fneg (k-cos y0 y1))) (else (k-sin y0 y1 1))))))))))
(define (m-tan x)
  (let ((ax (ahi x)))
    (cond ((%le ax 0x3fe921fb) (if (%lt ax 0x3e400000) x (k-tan x 0.0 0)))
          ((%le 0x7ff00000 ax) (m-nan))
          (else (match (rem-pio2 x) ((Rem rn y0 y1) (k-tan y0 y1 (%and rn 1))))))))
(define REM-TO-INT 6755399441055744.0) (define INV-PIO2 6.36619772367581382433e-01)
(define PIO2-1 1.57079632673412561417e+00) (define PIO2-1T 6.07710050650619224932e-11)
(define PIO2-2 6.07710050630396597660e-11) (define PIO2-2T 2.02226624879595063154e-21)
(define PIO2-3 2.02226624871116645580e-21) (define PIO2-3T 8.47842766036889956997e-32)
(define (rp-exp y) (%and (%shr (%fbits y) 52) 0x7ff))
(define (rp-round t fq c ct)
  (let* ((w0 (%fmul fq c)) (r (%fsub t w0))) (Frac r (%fsub (%fmul fq ct) (%fsub (%fsub t r) w0)))))
(define (rp-finish fq r w) (let ((y0 (%fsub r w))) (Rem (f->int fq) y0 (%fsub (%fsub r y0) w))))
(define (rp-reduce fq ex r1 w1)
  (if (%lt 16 (%sub ex (rp-exp (%fsub r1 w1))))
      (match (rp-round r1 fq PIO2-2 PIO2-2T)
        ((Frac a2 b2) (if (%lt 49 (%sub ex (rp-exp (%fsub a2 b2)))) (rp-round a2 fq PIO2-3 PIO2-3T) (Frac a2 b2))))
      (Frac r1 w1)))
(define (rp-medium x)
  (let* ((fq (%fsub (%fadd (%fmul x INV-PIO2) REM-TO-INT) REM-TO-INT)) (ex (%shr (ahi x) 20)) (r1 (%fsub x (%fmul fq PIO2-1))) (w1 (%fmul fq PIO2-1T)))
    (match (rp-reduce fq ex r1 w1) ((Frac r w) (rp-finish fq r w)))))
(define (rp-small x n)
  (let* ((c (%i2f n)) (z (%fsub x (%fmul c PIO2-1))) (y0 (%fsub z (%fmul c PIO2-1T)))) (Rem n y0 (%fsub (%fsub z y0) (%fmul c PIO2-1T)))))
(define (rp-multiple ax) (cond ((%le ax 0x400f6a7a) (cond ((%eq (%and ax 0xfffff) 0x921fb) 0) ((%le ax 0x4002d97c) 1) (else 2)))
  ((%le ax 0x401c463b) (cond ((%le ax 0x4015fdbc) (if (%eq ax 0x4012d97c) 0 3)) ((%eq ax 0x401921fb) 0) (else 4))) (else 0)))
(define (rem-pio2 x) (let* ((ax (ahi x)) (n (rp-multiple ax))) (cond ((%le 0x7ff00000 ax) (Rem 0 (m-nan) (m-nan))) ((%le 0x413921fb ax) (rp-large x ax)) ((%eq n 0) (rp-medium x)) (else (rp-small x (if (neg-bit? x) (%sub 0 n) n))))))
(define (rp-large x ax)
  (let* ((z0 (%bitsf (%or (%and (%fbits x) 0x000fffffffffffff) (%shl 1046 52)))) (t0 (%i2f (f->int z0))) (z1 (%fmul (%fsub z0 t0) TWO24)) (t1 (%i2f (f->int z1))) (z2 (%fmul (%fsub z1 t1) TWO24)) (tx (cond ((not-zero-f? z2) (list t0 t1 z2)) ((not-zero-f? t1) (list t0 t1)) (else (list t0)))) (r (rpl-large tx (%sub (%shr ax 20) 1046))))
    (if (neg-bit? x) (match r ((Rem n a b) (Rem (%sub 0 n) (fneg a) (fneg b)))) r)))
(define (not-zero-f? v) (if (%feq v 0.0) #f #t))
(define IPIO2-WORDS (list 0xa2f983 0x6e4e44 0x1529fc 0x2757d1 0xf534dd 0xc0db62 0x95993c 0x439041 0xfe5163 0xabdebb 0xc561b7 0x246e3a
  0x424dd2 0xe00649 0x2eea09 0xd1921c 0xfe1deb 0x1cb129 0xa73ee8 0x8235f5 0x2ebb44 0x84e99c 0x7026b4 0x5f7e41 0x3991d6 0x398353
  0x39f49c 0x845f8b 0xbdf928 0x3b1ff8 0x97ffde 0x05980f 0xef2f11 0x8b5a0a 0x6d1f6d 0x367ecf 0x27cb09 0xb74f46 0x3f669e 0x5fea2d
  0x7527ba 0xc7ebe5 0xf17b3d 0x0739f7 0x8a5292 0xea6bfb 0x5fb11f 0x8d5d08 0x560330 0x46fc7b 0x6babf0 0xcfbc20 0x9af436 0x1da9e3
  0x91615e 0xe61b08 0x659985 0x5f14a0 0x68408d 0xffd880 0x4d7327 0x310606 0x1556ca 0x73a8c9 0x60e27b 0xc08c6b ))
(define RPL-JK 4)
(define RPL-PIO2 (list 1.57079625129699707031e+00 7.54978941586159635335e-08 5.39030252995776476554e-15 3.28200341580791294123e-22
  1.27065575308067607349e-29))
(define (rpl-max0 v) (if (%lt v 0) 0 v))
(define (int-at ws i) (cond ((if (%null? ws) #t (< i 0)) 0) ((= i 0) (%car ws)) (else (int-at (%cdr ws) (- i 1)))))
(define (iq-head ws) (if (%null? ws) 0 (%car ws)))
(define (iq-tail ws) (if (%null? ws) ws (%cdr ws)))
(define (take-pad ws n) (if (<= n 0) (quote ()) (%cons (iq-head ws) (take-pad (iq-tail ws) (- n 1)))))
(define (drop-list ws n) (if (if (<= n 0) #t (%null? ws)) ws (drop-list (%cdr ws) (- n 1))))
(define (rev-prepend acc rest) (if (%null? acc) rest (rev-prepend (%cdr acc) (%cons (%car acc) rest))))
(define (zero-run lst) (if (%null? lst) 0 (if (= (%car lst) 0) (+ 1 (zero-run (%cdr lst))) 0)))
(define (iq-set ws i v) (cond ((< i 0) ws) ((= i 0) (if (%null? ws) (list v) (%cons v (%cdr ws)))) ((%null? ws) (%cons 0 (iq-set ws (- i 1) v))) (else (%cons (%car ws) (iq-set (%cdr ws) (- i 1) v)))))
(define (iq-prefix ws old) (cond ((%null? ws) old) ((%null? old) ws) (else (%cons (%car ws) (iq-prefix (%cdr ws) (%cdr old))))))
(define (rpl-f i) (if (< i 0) 0.0 (%i2f (int-at IPIO2-WORDS i))))
(define (rpl-head i end fr) (if (< i end) (rpl-head (+ i 1) end (%cons (rpl-f i) fr)) fr))
(define (rpl-dot xs ys acc) (if (if (%null? xs) #t (%null? ys)) acc (rpl-dot (%cdr xs) (%cdr ys) (%fadd acc (%fmul (%car xs) (%car ys))))))
(define (rpl-extend z qs fr iq xs jv q0 t jz)
  (if (< jz t) (rpl-settle z qs fr iq xs jv q0 jz)
      (let ((f2 (%cons (rpl-f (+ jv t)) fr))) (rpl-extend (rpl-dot xs f2 0.0) (%cons z qs) f2 iq xs jv q0 (+ t 1) jz))))
(define (rpl-distill qs z)
  (if (%null? qs) (Dist (quote ()) z)
      (let* ((fw (%i2f (f->int (%fmul z 5.9604644775390625e-08)))) (w (f->int (%fsub z (%fmul TWO24 fw)))))
        (match (rpl-distill (%cdr qs) (%fadd (%car qs) fw)) ((Dist ws r) (Dist (%cons w ws) r))))))
(define (rpl-top iq jz q0 z)
  (cond ((< 0 q0) (let* ((top (int-at iq (- jz 1))) (i (%shr top (- 24 q0))) (nt (%sub top (%shl i (- 24 q0))))) (Top (iq-set iq (- jz 1) nt) i (%shr nt (- 23 q0)))))
        ((= q0 0) (Top iq 0 (%shr (int-at iq (- jz 1)) 23)))
        (else (Top iq 0 (if (%flt z 0.5) 0 2)))))
(define (rpl-complement-go ws n carry acc)
  (if (<= n 0) (Comp (rev-prepend acc ws) carry)
      (let ((j (iq-head ws)))
        (rpl-complement-go (iq-tail ws) (- n 1) (if (= carry 0) (if (= j 0) 0 1) carry) (%cons (if (= carry 0) (if (= j 0) 0 (%sub 0x1000000 j)) (%sub 0xffffff j)) acc)))))
(define (rpl-mask iq jz q0)
  (cond ((= q0 1) (iq-set iq (- jz 1) (%and (int-at iq (- jz 1)) 0x7fffff)))
        ((= q0 2) (iq-set iq (- jz 1) (%and (int-at iq (- jz 1)) 0x3fffff)))
        (else iq)))
(define (rpl-round-z z ih carry q0) (if (= ih 2) (if (= carry 0) (%fsub 1.0 z) (%fsub (%fsub 1.0 z) (fscale 1.0 q0))) z))
(define (rpl-or-go ws n acc) (if (<= n 0) acc (rpl-or-go (iq-tail ws) (- n 1) (%or acc (iq-head ws)))))
(define (rpl-kfind lst k) (if (%null? lst) k (if (= (%car lst) 0) (rpl-kfind (%cdr lst) (+ k 1)) k)))
(define (rpl-settle z qs fr iq xs jv q0 jz)
  (match (rpl-distill qs z)
    ((Dist ws zd)
     (let* ((iq1 (iq-prefix ws iq)) (z1 (fscale zd q0)) (z2 (%fsub z1 (%fmul 8.0 (ffloor (%fmul z1 0.125))))) (n0 (f->int z2)) (z3 (%fsub z2 (%i2f n0))))
       (match (rpl-top iq1 jz q0 z3)
         ((Top iq2 part ih)
          (if (< 0 ih)
              (match (rpl-complement-go iq2 jz 0 (quote ()))
                ((Comp iq3 carry) (rpl-check (%cons z qs) fr (rpl-mask iq3 jz q0) xs jv q0 jz (+ n0 part 1) ih (rpl-round-z z3 ih carry q0))))
              (rpl-check (%cons z qs) fr iq2 xs jv q0 jz (+ n0 part) ih z3))))))))
(define (rpl-check qs fr iq xs jv q0 jz n ih z)
  (if (if (%feq z 0.0) (%eq (rpl-or-go (drop-list iq RPL-JK) (- jz RPL-JK) 0) 0) #f)
      (rpl-extend (%car qs) (%cdr qs) fr iq xs jv q0 (+ jz 1) (+ jz (rpl-kfind (rev (take-pad iq RPL-JK)) 1)))
      (rpl-result iq q0 jz n ih z)))
(define (rpl-trim ws s q)
  (let ((k (zero-run (rev (take-pad ws (+ s 1)))))) (Chop ws (- s k) (- q (* 24 k)))))
(define (rpl-chop iq jz q0 z)
  (if (%feq z 0.0) (rpl-trim iq (- jz 1) (- q0 24))
      (let ((zz (fscale z (- 0 q0)))) (if (%flt zz TWO24) (Chop (iq-set iq jz (f->int zz)) jz q0) (rpl-chop-split iq jz q0 zz)))))
(define (rpl-chop-split iq jz q0 zz)
  (let* ((fw (%i2f (f->int (%fmul zz 5.9604644775390625e-08)))) (lo (f->int (%fsub zz (%fmul TWO24 fw)))))
    (Chop (iq-set (iq-set iq jz lo) (+ jz 1) (f->int fw)) (+ jz 1) (+ q0 24))))
(define (rpl-fq lst q0 jz i qs fq)
  (if (< i 0) fq
      (let ((qs2 (%cons (%fmul (fscale 1.0 (- q0 (* 24 (- jz i)))) (%i2f (iq-head lst))) qs)))
        (rpl-fq (iq-tail lst) q0 jz (- i 1) qs2 (%cons (rpl-dot RPL-PIO2 qs2 0.0) fq)))))
(define (rpl-sum xs acc) (if (%null? xs) acc (rpl-sum (%cdr xs) (%fadd acc (%car xs)))))
(define (rpl-sgn ih v) (if (= ih 0) v (fneg v)))
(define (rpl-result iq q0 jz n ih z)
  (match (rpl-chop iq jz q0 z)
    ((Chop iq2 top q1)
     (let* ((fq (rpl-fq (rev (take-pad iq2 (+ top 1))) q1 top top (quote ()) (quote ()))) (fw (rpl-sum fq 0.0)))
       (Rem (%and n 7) (rpl-sgn ih fw) (rpl-sgn ih (rpl-sum (rev fq) (fneg fw))))))))
(define (rpl-large xs e0)
  (let* ((jv (rpl-max0 (/ (- e0 3) 24))) (fr (%cons (rpl-f jv) (rpl-head (- (+ jv 1) (len xs)) jv (quote ())))))
    (rpl-extend (rpl-dot xs fr 0.0) (quote ()) fr (quote ()) xs jv (- e0 (* 24 (+ jv 1))) 1 RPL-JK)))
(define PIO2-HI 1.57079632679489655800e+00) (define PIO2-LO 6.12323399573676603587e-17)
(define TINY120 (%bitsf 0x3870000000000000)) (define PI-HI 3.1415926535897931160e+00) (define PI-LO 1.2246467991473531772e-16)
(define ASIN-P (list 1.66666666666666657415e-01 -3.25565818622400915405e-01 2.01212532134862925881e-01 -4.00555345006794114027e-02
  7.91534994289814532176e-04 3.47933107596021167570e-05))
(define ASIN-Q (list -2.40339491173441421878e+00 2.02094576023350569471e+00 -6.88283971605453293030e-01
  7.70381505559019352791e-02))
(define (asin-r z) (%fdiv (%fmul z (poly z ASIN-P)) (%fadd 1.0 (%fmul z (poly z ASIN-Q)))))
(define (asin-big x ix)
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
(define (atan-sum hi lo x)
  (let* ((z (%fmul x x)) (w (%fmul z z)) (s (%fadd (%fmul z (poly w AT-EVEN)) (%fmul w (poly w AT-ODD))))) (%fsub hi (%fsub (%fsub (%fmul x s) lo) x))))
(define (atan-abs ax ix)
  (cond ((%lt ix 0x3fdc0000) (atan-sum 0.0 0.0 ax))
        ((%lt ix 0x3fe60000) (atan-sum (at0 ATAN-HI) (at0 ATAN-LO) (%fdiv (%fsub (%fmul 2.0 ax) 1.0) (%fadd 2.0 ax))))
        ((%lt ix 0x3ff30000) (atan-sum (at1 ATAN-HI) (at1 ATAN-LO) (%fdiv (%fsub ax 1.0) (%fadd ax 1.0))))
        ((%lt ix 0x40038000) (atan-sum (at2 ATAN-HI) (at2 ATAN-LO) (%fdiv (%fsub ax 1.5) (%fadd 1.0 (%fmul 1.5 ax)))))
        ((%le 0x44100000 ix) (%fadd (at3 ATAN-HI) TINY120))
        (else (atan-sum (at3 ATAN-HI) (at3 ATAN-LO) (%fdiv -1.0 ax)))))
(define (m-atan x)
  (let ((ix (ahi x)))
    (if (if (fnan? x) #t (%lt ix 0x3e400000)) x (let ((z (atan-abs (fabs x) ix))) (if (neg-bit? x) (fneg z) z)))))
(define (atan2-half m) (if (%eq (%and m 1) 0) (%fdiv PI-HI 2.0) (%fdiv (fneg PI-HI) 2.0)))
(define (atan2-inf m) (cond ((%eq m 0) (%fdiv PI-HI 4.0)) ((%eq m 1) (%fdiv (fneg PI-HI) 4.0)) ((%eq m 2) (%fdiv (%fmul 3.0 PI-HI)
  4.0)) (else (%fdiv (%fmul -3.0 PI-HI) 4.0))))
(define (atan2-combine m z) (cond ((%eq m 0) z) ((%eq m 1) (fneg z)) ((%eq m 2) (%fsub PI-HI (%fsub z PI-LO))) (else (%fsub (%fsub
  z PI-LO) PI-HI))))
(define (m-atan2 y x)
  (let* ((ix (hiw x)) (iy (hiw y)) (m (%or (%and (%shr iy 31) 1) (%and (%shr ix 30) 2))) (ax (ahi x)) (ay (ahi y)))
    (cond ((or (fnan? x) (fnan? y)) (%fadd x y))
          ((%eq (%or (%sub ix 0x3ff00000) (lo32 x)) 0) (m-atan y))
          ((%eq (%or ay (lo32 y)) 0) (cond ((%le m 1) y) ((%eq m 2) PI-HI) (else (fneg PI-HI))))
          ((%eq (%or ax (lo32 x)) 0) (atan2-half m))
          ((%eq ax 0x7ff00000) (atan2-xinf m ay))
          ((%lt (%add ax 0x4000000) ay) (atan2-half m))
          ((%eq ay 0x7ff00000) (atan2-half m))
          (else (atan2-general m x y)))))
(define (atan2-xinf m ay) (if (%eq ay 0x7ff00000) (atan2-inf m) (cond ((%eq m 0) 0.0) ((%eq m 1) -0.0) ((%eq m 2) PI-HI) (else (fneg PI-HI)))))
(define (atan2-general m x y)
  (let ((ax (ahi x)) (ay (ahi y)))
    (let ((z (if (if (%eq (%and m 2) 0) #f (%lt (%add ay 0x4000000) ax)) 0.0 (m-atan (fabs (%fdiv y x)))))) (atan2-combine m z))))

(define LN2-FULL 0.693147180559945309417232121458176568)
(define KLN2 (%bitsf 0x40962066151add8b))
(define (expo2 x) (%fmul (%fmul (m-exp (%fsub x KLN2)) (fpow2 1021)) (fpow2 1021)))
(define (m-sinh x) (let* ((ax (fabs x)) (w (hiw ax)) (h (if (neg-bit? x) -0.5 0.5))) (cond ((%le 0x40862e42 w) (%fmul (%fmul 2.0
  h) (expo2 ax))) ((%lt w 0x3e600000) x) (else (let ((t (m-expm1 ax))) (if (%lt w 0x3ff00000) (%fmul h (%fsub (%fmul 2.0 t) (%fdiv
  (%fmul t t) (%fadd t 1.0)))) (%fmul h (%fadd t (%fdiv t (%fadd t 1.0))))))))))
(define (m-cosh x0) (let* ((x (fabs x0)) (w (hiw x))) (cond ((%lt w 0x3fe62e42) (if (%lt w 0x3e600000) (%fadd 1.0 (%fmul 0.5
  (%fmul x x))) (let ((t (m-expm1 x))) (%fadd 1.0 (%fdiv (%fmul t t) (%fmul 2.0 (%fadd 1.0 t))))))) ((%lt w 0x40862e42) (let ((t
  (m-exp x))) (%fmul 0.5 (%fadd t (%fdiv 1.0 t))))) (else (expo2 x)))))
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
(define HYP-SPLIT 134217729.0)
(define (hyp-sq x)
(let* ((xc (%fmul x HYP-SPLIT)) (xh (%fadd (%fsub x xc) xc)) (xl (%fsub x xh)) (hi (%fmul x x)) (lo (%fadd (%fadd (%fsub (%fmul xh
  xh) hi) (%fmul (%fmul 2.0 xh) xl)) (%fmul xl xl)))) (list hi lo)))
(define (hypot-scaled x y ex ey)
(let* ((k (cond ((< (+ 0x3ff 510) ex) 1) ((< ey (- 0x3ff 450)) -1) (else 0))) (z (cond ((= k 1) (%bitsf 0x6bb0000000000000)) ((= k
  -1) (%bitsf 0x1430000000000000)) (else 1.0))) (s (cond ((= k 1) (%bitsf 0x1430000000000000)) ((= k -1) (%bitsf
  0x6bb0000000000000)) (else 1.0))) (a (hyp-sq (%fmul x s))) (b (hyp-sq (%fmul y s)))) (%fmul z (%fsqrt (%fadd (%fadd (%fadd (at1 b) (at1 a)) (at0 b)) (at0 a))))))
(define (m-hypot x0 y0) (let* ((ux (%and (%fbits x0) MAG-MASK)) (uy (%and (%fbits y0) MAG-MASK)) (big (%lt ux uy)) (ua (if big uy
  ux)) (ub (if big ux uy)) (x (%bitsf ua)) (y (%bitsf ub)) (ex (%shr ua 52)) (ey (%shr ub 52))) (cond ((= ey 0x7ff) y) ((or (= ex
  0x7ff) (= ub 0)) x) ((< 64 (- ex ey)) (%fadd x y)) (else (hypot-scaled x y ex ey)))))
(define (mod-shl r d my)
(if (< d 1) r (let ((s (if (< d 9) d 9))) (mod-shl (%rem (%shl r s) my) (- d s) my))))
(define (fmod-finite x y) (let* ((mx (fdecompose x)) (my (fdecompose y)) (ey (%cdr my)) (r (mod-shl (%rem (%car mx) (%car my)) (-
  (%cdr mx) ey) (%car my))) (v (fscale (%i2f r) ey))) (if (neg-bit? x) (fneg v) v)))
(define (m-fmod x y) (cond ((or (fnan? x) (fnan? y)) (%fadd x y)) ((or (finf? x) (%feq y 0.0)) (m-nan)) ((finf? y) x) ((%flt (fabs
  x) (fabs y)) x) (else (fmod-finite x y))))
(define (m-round-half-even x) (if (fintegral? x) x (let* ((f (ffloor x)) (d (%fsub x f)) (r (cond ((%flt d 0.5) f) ((%flt 0.5 d)
  (%fadd f 1.0)) ((%eq (%and (f->int f) 1) 0) f) (else (%fadd f 1.0))))) (if (if (%feq r 0.0) (neg-bit? x) #f) FNEG0 r))))
