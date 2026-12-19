; sort.qc: table.sort (ltablib.c's auxsort and partition). The loops are self tail calls with their
; state as arguments: the same comparisons and element reads and writes in the same order as Lua,
; with the values Lua keeps on its stack passed on rather than read again, so an inconsistent
; comparator or a proxy table sees what it sees under lua5.4. Lua randomizes the pivot after badly
; unbalanced partitions (seeded from the clock); this uses the middle element throughout. Elements
; go through metamethods, as lua_geti and lua_seti do: the writes are heap-set (prims.qc).

; Arrays of this many elements or more are "too big" (Lua's INT_MAX bound).
(define SORT-ARRAY-LIMIT 2147483647)

; Whether a sorts before b: the comparator's first result, or `<` when there is none.
(define (sort-less cmp a b)
  (if (nil? cmp) (< a b) (if (cmp a b) #t #f)))

; t[i] = vi, then t[j] = vj (Lua's set2).
(define (sort-put2 t i vi j vj)
  (heap-set t i vi)
  (heap-set t j vj))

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

; The first index k, from k up to top, whose element ak does not sort before pivot; returns k and ak.
(define (sort-scan-up t cmp top pivot k ak)
  (if (sort-less cmp ak pivot)
      (do (if (= k top) (lib-error "invalid order function for sorting"))
          (sort-scan-up t cmp top pivot (+ k 1) (get t (+ k 1))))
      (return k ak)))

; The last index k, from k down to i, whose element ak is not sorted after pivot; returns k and ak.
(define (sort-scan-down t cmp i pivot k ak)
  (if (sort-less cmp pivot ak)
      (do (if (< k i) (lib-error "invalid order function for sorting"))
          (sort-scan-down t cmp i pivot (- k 1) (get t (- k 1))))
      (return k ak)))

; The partition step at i (the scan up's start) and j (the scan down's): swaps the pair and goes on
; until the scans cross, then puts the pivot at the crossing (the final index) and returns it.
(define (sort-partition-step t cmp top pivot i j)
  (let-values ((i2 ai) (sort-scan-up t cmp top pivot (+ i 1) (get t (+ i 1))))
    (let-values ((j2 aj) (sort-scan-down t cmp i pivot (- j 1) (get t (- j 1))))
      (if (< j2 i2)
          (do (sort-put2 t top ai i2 pivot) i2)
          (do (sort-put2 t i2 aj j2 ai) (sort-partition-step t cmp top pivot i2 j2))))))

; Partitions lo..up around pivot, which sits at up - 1; returns its final index.
(define (sort-partition t cmp lo up pivot)
  (sort-partition-step t cmp (- up 1) pivot lo (- up 1)))

; Sorts lo..up: the three ends are ordered, the middle becomes the pivot, the span is partitioned
; and the smaller side recursed into (the larger one is the tail call, a loop).
(define (sort-auxsort t cmp l u)
  (if (< l u)
      (let ((p (sort-three t cmp l u)))
        (if (nil? p)
            nil
            (let ((pivot (get t p)) (aup1 (get t (- u 1))))
              (sort-put2 t p aup1 (- u 1) pivot)
              (let ((q (sort-partition t cmp l u pivot)))
                (if (< (- q l) (- u q))
                    (do (sort-auxsort t cmp l (- q 1)) (sort-auxsort t cmp (+ q 1) u))
                    (do (sort-auxsort t cmp (+ q 1) u) (sort-auxsort t cmp l (- q 1))))))))
      nil))

(defnative (table.sort ...)
  (let ((n (nargs)) (t (check-table (get-va 0) 0 "table.sort" (nargs))))
    (let ((len (lib-len t)) (cmp (get-va 1)))
      (if (> len 1)
          (do (if (>= len SORT-ARRAY-LIMIT) (arg-error 0 "table.sort" "array too big"))
              (if (and (not (nil? cmp)) (not (function? cmp)))
                  (type-error 1 "table.sort" "function" cmp n))
              (sort-auxsort t cmp 1 len)))
      (return))))
