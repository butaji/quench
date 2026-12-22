; sort.qc: the one sort of the shared core, used by Lua's table.sort and JS's Array.prototype.sort. Stable merge
; sort on heap words; (less x y) is a truth value (0 and #f are false). Depends on nothing but itself.
;   (vsort! b lo hi less)      sorts words [lo, hi) of block b in place (one scratch block of hi-lo words)
;   (vreverse! b lo hi)        reverses words [lo, hi) of block b in place
;   (vswap! b i j)             swaps words i and j of block b
;   (lsort xs less)            the stable sorted new list of xs (xs is not changed)
(define (vswap! b i j) (let ((x (%load b i))) (%store b i (%load b j)) (%store b j x) 0))
(define (vrev-go! b i j) (if (%lt i j) (begin (vswap! b i j) (vrev-go! b (%add i 1) (%sub j 1))) 0))
(define (vreverse! b lo hi) (vrev-go! b lo (%sub hi 1)))
; insertion sort: x goes to word j, the larger words before it (not before lo) moved one right
(define (vsink! b x lo j less)
  (if (and (%lt lo j) (less x (%load b (%sub j 1))))
      (begin (%store b j (%load b (%sub j 1))) (vsink! b x lo (%sub j 1) less))
      (%store b j x)))
(define (vins-run! b i lo hi less)
  (if (%lt i hi) (begin (vsink! b (%load b i) lo i less) (vins-run! b (%add i 1) lo hi less)) 0))
; copies words [i, end) of b into the scratch t, where scratch word k is b's word base+k
(define (vcopy! b t base i end)
  (if (%lt i end) (begin (%store t (%sub i base) (%load b i)) (vcopy! b t base (%add i 1) end)) 0))
; merges the saved left run (scratch from p, up to mid) with b's right run (from j, up to hi) into b from k
(define (vmerge! b t base p j k mid hi less)
  (cond ((%le mid p) 0)
        ((and (%lt j hi) (less (%load b j) (%load t (%sub p base))))
         (begin (%store b k (%load b j)) (vmerge! b t base p (%add j 1) (%add k 1) mid hi less)))
        (else (begin (%store b k (%load t (%sub p base))) (vmerge! b t base (%add p 1) j (%add k 1) mid hi less)))))
; merge sort of [lo, hi): runs under 8 by insertion, the merge skipped when the halves are in order
(define (vmsort! b t base lo hi less)
  (if (%lt (%sub hi lo) 8) (vins-run! b (%add lo 1) lo hi less)
      (let ((mid (%shr (%add lo hi) 1)))
        (vmsort! b t base lo mid less)
        (vmsort! b t base mid hi less)
        (if (less (%load b mid) (%load b (%sub mid 1)))
            (begin (vcopy! b t base lo mid) (vmerge! b t base lo mid lo mid hi less))
            0))))
(define (vsort! b lo hi less)
  (if (%lt (%sub hi lo) 2) 0 (vmsort! b (%alloc (%sub hi lo)) lo lo hi less)))
; list length onto n; list xs stored from word i of b; the words of b from i down to 0 consed onto acc
(define (sort-len xs n) (if (%null? xs) n (sort-len (%cdr xs) (%add n 1))))
(define (sort-fill! b xs i) (if (%null? xs) 0 (begin (%store b i (%car xs)) (sort-fill! b (%cdr xs) (%add i 1)))))
(define (sort-back b i acc) (if (%lt i 0) acc (sort-back b (%sub i 1) (%cons (%load b i) acc))))
(define (lsort xs less)
  (let* ((n (sort-len xs 0)) (b (%alloc n)))
    (sort-fill! b xs 0)
    (vsort! b 0 n less)
    (sort-back b (%sub n 1) (quote ()))))
