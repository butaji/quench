; sort.qc: table.sort (ltablib.c's auxsort and partition). Transitional: the loops are set! and
; while until self tail calls compile to loops, then they become tail calls with the state as
; arguments. The same comparisons and element reads and writes in the same order as Lua, with the
; values Lua keeps on its stack passed on rather than read again, so an inconsistent comparator or a
; proxy table sees what it sees under lua5.4. Lua randomizes the pivot after badly unbalanced partitions (seeded from the clock); this uses the
; middle element throughout. Elements go through metamethods, as lua_geti and lua_seti do.

; Arrays of this many elements or more are "too big" (Lua's INT_MAX bound).
(define SORT-ARRAY-LIMIT 2147483647)

; Whether a sorts before b: the comparator's first result, or `<` when there is none.
(define (sort-less cmp a b)
  (if (nil? cmp) (< a b) (if (cmp a b) #t #f)))

; t[i] = vi, then t[j] = vj (Lua's set2).
(define (sort-put2 t i vi j vj)
  (put! t i vi)
  (put! t j vj))

; The middle element p of lo..up, ordered against lo and up (the span has at least three elements).
(define (sort-middle t cmp lo p up)
  (let ((ap (get t p)) (alo (get t lo)))
    (if (sort-less cmp ap alo)
        (sort-put2 t p alo lo ap)
        (let ((aup (get t up)))
          (if (sort-less cmp aup ap) (sort-put2 t p aup up ap))))))

; Orders t[lo], t[p], t[up] and returns p, or nil when the span has no more to partition.
(define (sort-three t cmp lo up)
  (let ((alo (get t lo)) (aup (get t up)))
    (if (sort-less cmp aup alo) (sort-put2 t lo aup up alo)))
  (if (= (- up lo) 1)
      nil
      (let ((p (// (+ lo up) 2)))
        (sort-middle t cmp lo p up)
        (if (= (- up lo) 2) nil p))))

; The first index after i, up to top, whose element does not sort before pivot, and its element.
(define (sort-scan-up t cmp i top pivot)
  (let ((k (+ i 1)) (ak (get t (+ i 1))))
    (while (sort-less cmp ak pivot)
      (if (= k top) (lib-error "invalid order function for sorting"))
      (set! k (+ k 1))
      (set! ak (get t k)))
    (return k ak)))

; The last index before j, down to i, whose element is not sorted after pivot, and its element.
(define (sort-scan-down t cmp j i pivot)
  (let ((k (- j 1)) (ak (get t (- j 1))))
    (while (sort-less cmp pivot ak)
      (if (< k i) (lib-error "invalid order function for sorting"))
      (set! k (- k 1))
      (set! ak (get t k)))
    (return k ak)))

; Partitions lo..up around pivot, which sits at up - 1; returns its final index.
(define (sort-partition t cmp lo up pivot)
  (let ((i lo) (j (- up 1)) (top (- up 1)) (p nil))
    (while (nil? p)
      (let-values ((i2 ai) (sort-scan-up t cmp i top pivot))
        (let-values ((j2 aj) (sort-scan-down t cmp j i pivot))
          (set! i i2)
          (set! j j2)
          (if (< j i)
              (do (sort-put2 t top ai i pivot) (set! p i))
              (sort-put2 t i aj j ai)))))
    p))

; Sorts lo..up: the three ends are ordered, the middle becomes the pivot, the span is partitioned
; and the smaller side recursed into (the larger one is the loop's next span).
(define (sort-auxsort t cmp lo up)
  (let ((l lo) (u up))
    (while (< l u)
      (let ((p (sort-three t cmp l u)))
        (if (nil? p)
            (set! l u)
            (let ((pivot (get t p)) (aup1 (get t (- u 1))))
              (sort-put2 t p aup1 (- u 1) pivot)
              (let ((q (sort-partition t cmp l u pivot)))
                (if (< (- q l) (- u q))
                    (do (sort-auxsort t cmp l (- q 1)) (set! l (+ q 1)))
                    (do (sort-auxsort t cmp (+ q 1) u) (set! u (- q 1)))))))))))

(defnative (table.sort ...)
  (let ((n (nargs)) (t (check-table (get-va 0) 0 "table.sort" (nargs))))
    (let ((len (lib-len t)) (cmp (get-va 1)))
      (if (> len 1)
          (do (if (>= len SORT-ARRAY-LIMIT) (arg-error 0 "table.sort" "array too big"))
              (if (and (not (nil? cmp)) (not (function? cmp)))
                  (type-error 1 "table.sort" "function" cmp n))
              (sort-auxsort t cmp 1 len)))
      (return))))
