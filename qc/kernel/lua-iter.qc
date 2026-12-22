; lua-iter.qc: next, pairs and ipairs of lua-lib.qc: the key order of a table and the iterators over it.

(define IPAIRS-FN (fn (this ys) (ipairs-step ys)))
(define NEXT-FN (fn (this xs) (lib-next xs)))
; the first argument, which must be given (any value, nil included)
(define (any-arg xs fname) (if (%lt (argc xs) 1) (bad-arg 1 fname (quote "value expected")) (first xs)))
(define (lib-ipairs xs) (list3 IPAIRS-FN (any-arg xs (quote ipairs)) 0))
(define (ipairs-step ys)
  (let* ((i (%add 1 (nth-arg ys 1))) (v (index (first ys) i)))
    (if (%null? v) (list1 (quote ())) (%cons i (list1 v)))))
(define (list3 a b c) (%cons a (%cons b (list1 c))))
; next walks a table by position: positions 0..n-1 are the array part (key p+1), positions from the array
; block's size A on are the hash body's slots (A + slot). A key's position comes from its own slot (one probe),
; so each step is O(1) amortized; a hash entry of an array key always holds nil, so no key is met twice.
(define (lib-next xs)
  (let* ((t (table-arg (first xs) (quote next))) (k (nth-arg xs 1)))
    (next-from t (if (%null? k) 0 (key-pos t (norm-key k))))))
(define (array-key? t k m) (if (int? k) (if (%lt 0 k) (%le k m) #f) #f))
; the position after key k: its array slot (a key of the array block cleared during the walk too), else
; after its own entry's position (lang.qc)
(define (key-pos t k)
  (if (array-key? t k (%load t T-N)) k
      (let ((j (own-pos t k)))
        (cond ((%le 0 j) (%add (ta-cap t) (%add j 1)))
              ((array-key? t k (ta-cap t)) k)
              (else (lua-error (quote "invalid key to 'next'")))))))
(define (next-from t p)
  (if (%lt p (%load t T-N))
      (let ((v (%load (%load t T-ARRAY) p))) (if (%null? v) (next-from t (%add p 1)) (%cons (%add p 1) (list1 v))))
      (let ((e (own-from t (if (%lt p (ta-cap t)) 0 (%sub p (ta-cap t)))))) (if (%null? e) (list1 (quote ())) e))))
; pairs: a __pairs metamethod's results, else next, t, nil
(define (lib-pairs xs)
  (let* ((t (any-arg xs (quote pairs))) (h (meta-of t (quote __pairs))))
    (if (%null? h) (list3 NEXT-FN t (quote ())) (call h (quote ()) (list1 t)))))
