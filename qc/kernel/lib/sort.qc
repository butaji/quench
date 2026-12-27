(define (vpart b lo hi)
  (let* ((n (%sub hi lo)) (t (%alloc n)))
    (let go ((i 0)) (if (%lt i n) (begin (%store t i (%load b (%add lo i))) (go (%add i 1))) t))))
(define (vsort-owned c lo hi less)
  (changes c)
  (let* ((sink
           (fn (x lo j)
             (if (if (%lt lo j) (less x (%load c (%sub j 1))) #f)
               (begin (%store c j (%load c (%sub j 1))) (sink x lo (%sub j 1)))
               (%store c j x))))
         (ins-run (fn (i lo hi) (if (%lt i hi) (begin (sink (%load c i) lo i) (ins-run (%add i 1) lo hi)) 0)))
         (merge
           (fn (t base p j k mid hi)
             (cond
               ((%le mid p) 0)
               ((if (%lt j hi) (less (%load c j) (%load t (%sub p base))) #f)
                (begin (%store c k (%load c j)) (merge t base p (%add j 1) (%add k 1) mid hi)))
               (else (begin (%store c k (%load t (%sub p base))) (merge t base (%add p 1) j (%add k 1) mid hi))))))
         (halves
           (fn (lo hi)
             (if (%lt (%sub hi lo) 8)
               (ins-run (%add lo 1) lo hi)
               (let ((mid (%shr (%add lo hi) 1)))
                 (begin
                   (halves lo mid)
                   (halves mid hi)
                   (if (less (%load c mid) (%load c (%sub mid 1))) (merge (vpart c lo mid) lo lo mid lo mid hi) 0)))))))
    (begin (halves lo hi) c)))
(define (lsort xs less) (let ((n (len xs))) (list-back (vsort-owned (block-from xs) 0 n less) (%sub n 1) (quote ()))))
