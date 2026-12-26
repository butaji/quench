(define HEX-ROOM 72057594037927936)
(define (exp-width bits) (if (%eq bits 32) 23 52))
(define (inf-bits bits) (if (%eq bits 32) 2139095040 9218868437227405312))
(define (least-power bits) (if (%eq bits 32) -149 -1074))
(define (hex-full? m) (-> (int) truth) (%le HEX-ROOM m))
(define (hex-more m d) (-> (int int) int) (if (hex-full? m) (%or m (if (%eq d 0) 0 1)) (%add (%mul m 16) d)))
(define (half-even m s) (-> (int int) int)
  (cond
    ((%lt s 1) (%shl m (%sub 0 s)))
    ((%lt 61 s) 0)
    (else
      (let* ((q (%shr m s)) (r (%sub m (%shl q s))) (half (%shl 1 (%sub s 1))))
        (if (if (%eq r half) (%eq (%and q 1) 1) (%lt half r)) (%add q 1) q)))))
(define (hex-bits m e bits) (-> (int int int) int)
  (if (%eq m 0)
    0
    (let* ((w (exp-width bits))
           (low (least-power bits))
           (top (%add (int-bits m) e))
           (u (max-int low (%sub (%sub top 1) w))))
      (cond
        ((%lt (if (%eq bits 32) 128 1024) top) (inf-bits bits))
        ((%lt top low) 0)
        (else
          (let ((q (half-even m (%sub u e))))
            (min-int (inf-bits bits) (if (%lt q (%shl 1 w)) q (%add (%shl (%sub u low) w) q)))))))))
