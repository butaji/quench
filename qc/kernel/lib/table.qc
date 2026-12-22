; table.qc: the one shared hashed table and set of QC, for every table and set that a search over a list would
; otherwise make. Keys are compared by %eq? and hashed by %hash unless a caller gives both (the -by forms);
; a value is anything. Open addressing with linear probing; a table is a 2-word block (count, body), and a
; body is a block of 2*cap words, key then value per slot, cap a power of 2. An empty key slot holds the
; body itself: that block is never a user key, so no marker needs a top-level binding (a library fn must
; not name one). Depends on nothing but %ops.
;   (tbl-new n)                    a table with room for about n entries (n >= 0)
;   (tbl-get t k miss)             the value of k, or miss when absent
;   (tbl-has? t k)                 #t or #f
;   (tbl-put! t k v)               sets k to v (adds or replaces); returns t; doubles when over 3/4 full
;   (tbl-count t)                  the number of keys
;   (tbl-keys t)                   a list of the keys (any order)
;   (tbl-set-of xs)                a table whose keys are the elements of list xs (values #t)
;   (tbl-get-by t k miss hash eq)  (tbl-put-by! t k v hash eq): the same with a caller's hash and equality
;   (tbl-term-hash x)              a structural hash of a QC datum (equal data hash alike)
;   (tbl-equal? a b)               structural equality of data: pairs element-wise, else %eq?
(define (TBL-MIN-CAP) 8)
(define (TBL-LOAD-NUM) 3)
(define (TBL-LOAD-DEN) 4)
(define (TBL-HASH-MASK) 140737488355327)   ; 2^47 - 1: the range of %hash, kept so a combined hash stays an int
(define (TBL-MULT) 31)
(define (TBL-SEED) 0)
(define (TBL-NIL-HASH) 1)

; ---- bodies: slot i holds its key at word 2i and its value at word 2i+1 ----
(define (tbl-cap b) (%shr (%len b) 1))
(define (tbl-mask b) (%sub (tbl-cap b) 1))
(define (tbl-blank! b i) (if (%le (tbl-cap b) i) b (begin (%store b (%mul 2 i) b) (tbl-blank! b (%add i 1)))))
; a body of cap slots, every key empty
(define (tbl-body cap) (tbl-blank! (%alloc (%mul 2 cap)) 0))
(define (tbl-cap-for n c) (if (%lt (%mul (TBL-LOAD-NUM) c) (%mul (TBL-LOAD-DEN) n)) (tbl-cap-for n (%mul 2 c)) c))
(define (tbl-new n)
  (let ((t (%alloc 2)))
    (begin (%store t 0 0) (%store t 1 (tbl-body (tbl-cap-for n (TBL-MIN-CAP)))) t)))

; ---- probing: the slot of k, or the empty slot that ends k's probe from slot i ----
(define (tbl-hit? b i) (if (%eq? (%load b (%mul 2 i)) b) #f #t))
(define (tbl-probe b k i mask eq)
  (let ((kk (%load b (%mul 2 i))))
    (cond ((%eq? kk b) i)
          ((eq kk k) i)
          (else (tbl-probe b k (%and (%add i 1) mask) mask eq)))))
; the slot of k in table t, or the empty slot ending its probe; hashed by the caller's hash
(define (tbl-find t k hash eq)
  (let* ((b (%load t 1)) (mask (tbl-mask b)))
    (tbl-probe b k (%and (hash k) mask) mask eq)))
; the first empty slot of body b from slot i on
(define (tbl-free b i mask)
  (if (%eq? (%load b (%mul 2 i)) b) i (tbl-free b (%and (%add i 1) mask) mask)))
(define (tbl-place! nb k v hash)
  (let* ((mask (tbl-mask nb)) (i (tbl-free nb (%and (hash k) mask) mask)))
    (begin (%store nb (%mul 2 i) k) (%store nb (%add 1 (%mul 2 i)) v) 0)))

; ---- growth: the live entries of old, from slot i on, go into nb ----
(define (tbl-move! old i nb hash)
  (if (%le (tbl-cap old) i) 0
      (begin (if (%eq? (%load old (%mul 2 i)) old) 0
                 (tbl-place! nb (%load old (%mul 2 i)) (%load old (%add 1 (%mul 2 i))) hash))
             (tbl-move! old (%add i 1) nb hash))))
; t's body doubled, its entries kept
(define (tbl-grow! t hash)
  (let* ((old (%load t 1)) (nb (tbl-body (%mul 2 (tbl-cap old)))))
    (begin (tbl-move! old 0 nb hash) (%store t 1 nb) t)))
; #t when one more key would pass 3/4 of the slots
(define (tbl-full? t)
  (%lt (%mul (TBL-LOAD-NUM) (tbl-cap (%load t 1))) (%mul (TBL-LOAD-DEN) (%add 1 (%load t 0)))))

; ---- the operations ----
(define (tbl-id-hash k) (%hash k))
(define (tbl-id-eq a b) (%eq? a b))
(define (tbl-count t) (%load t 0))
(define (tbl-get-by t k miss hash eq)
  (let* ((b (%load t 1)) (i (tbl-find t k hash eq)))
    (if (tbl-hit? b i) (%load b (%add 1 (%mul 2 i))) miss)))
(define (tbl-put-by! t k v hash eq)
  (let* ((b (%load t 1)) (i (tbl-find t k hash eq)))
    (cond ((tbl-hit? b i) (begin (%store b (%add 1 (%mul 2 i)) v) t))
          ((tbl-full? t) (begin (tbl-grow! t hash) (tbl-put-by! t k v hash eq)))
          (else (begin (%store b (%mul 2 i) k) (%store b (%add 1 (%mul 2 i)) v)
                       (%store t 0 (%add 1 (%load t 0))) t)))))
(define (tbl-get t k miss) (tbl-get-by t k miss tbl-id-hash tbl-id-eq))
(define (tbl-has? t k) (tbl-hit? (%load t 1) (tbl-find t k tbl-id-hash tbl-id-eq)))
(define (tbl-put! t k v) (tbl-put-by! t k v tbl-id-hash tbl-id-eq))
(define (tbl-keys-go b i acc)
  (if (%le (tbl-cap b) i) acc
      (tbl-keys-go b (%add i 1) (if (%eq? (%load b (%mul 2 i)) b) acc (%cons (%load b (%mul 2 i)) acc)))))
(define (tbl-keys t) (tbl-keys-go (%load t 1) 0 (quote ())))
(define (tbl-fill t xs) (if (%null? xs) t (tbl-fill (tbl-put! t (%car xs) #t) (%cdr xs))))
(define (tbl-set-of xs) (tbl-fill (tbl-new 0) xs))

; ---- structure: a hash and an equality over data (pairs, then the atoms by %hash and %eq?) ----
(define (tbl-pair? x) (if (%null? x) #f (%eq? (%kind x) (quote list))))
(define (tbl-mix h x) (%and (%add (%mul h (TBL-MULT)) x) (TBL-HASH-MASK)))
; the cdr spine of a pair, from x on, each car's hash combined into h in order; a non-pair tail last
(define (tbl-spine h x)
  (cond ((%null? x) (tbl-mix h (TBL-NIL-HASH)))
        ((tbl-pair? x) (tbl-spine (tbl-mix h (tbl-term-hash (%car x))) (%cdr x)))
        (else (tbl-mix h (%hash x)))))
(define (tbl-term-hash x)
  (cond ((%null? x) (TBL-NIL-HASH))
        ((tbl-pair? x) (tbl-spine (TBL-SEED) x))
        (else (%hash x))))
(define (tbl-equal? a b)
  (if (tbl-pair? a)
      (if (tbl-pair? b)
          (if (tbl-equal? (%car a) (%car b)) (tbl-equal? (%cdr a) (%cdr b)) #f)
          #f)
      (if (%eq? a b) #t #f)))
