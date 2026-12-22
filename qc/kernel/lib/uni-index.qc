; uni-index.qc: the lookups of the RegExp property escapes over the tables of uni-data.qc. Nothing here runs at load:
; a table is built from its quoted rows and kept in UNI-MEMO on the first \p that needs it. Its ranges become a block of
; words (lo, hi per range, sorted), and uni-in? bisects it. The parser leaves each \p item as (prop NEG NAME VALUE)
; with its name bytes; uni-bind replaces those with (tab . BLOCK) or (ntab . BLOCK) before the matcher runs (re.qc).
(define (UNI-PAIR) 2)
(define UNI-MEMO (tbl-new 8))                                      ; key -> built table, built on first use
(define (uni-memo key make)
  (let ((v (tbl-get UNI-MEMO key #f)))
    (if (%eq? v #f) (let ((t (make))) (begin (tbl-put! UNI-MEMO key t) t)) v)))
(define (uni-put-ranges t rows)                                    ; a table of NAME -> block of its ranges
  (if (%null? rows) t (uni-put-ranges (tbl-put! t (%car (%car rows)) (uni-block (%cdr (%car rows)))) (%cdr rows))))
(define (uni-put-aliases t rows)                                   ; a table of ALIAS -> CANONICAL
  (if (%null? rows) t (uni-put-aliases (tbl-put! t (%car (%car rows)) (%car (%cdr (%car rows)))) (%cdr rows))))
(define (uni-count xs n) (if (%null? xs) n (uni-count (%cdr xs) (%add n 1))))
(define (uni-fill! b xs i) (if (%null? xs) b (begin (%store b i (%car xs)) (uni-fill! b (%cdr xs) (%add i 1)))))
(define (uni-block xs) (uni-fill! (%alloc (uni-count xs 0)) xs 0))  ; the flat ranges as a block
(define (uni-in? b c) (uni-bisect b c 0 (%shr (%len b) 1)))         ; 1 if some range [lo, hi] of block b holds c
(define (uni-bisect b c lo hi)                                     ; the ranges [lo, hi) of b
  (if (%le hi lo) 0
      (let* ((mid (%shr (%add lo hi) 1))
             (a (%load b (%mul (UNI-PAIR) mid)))
             (z (%load b (%add (%mul (UNI-PAIR) mid) 1))))
        (cond ((%lt c a) (uni-bisect b c lo mid))
              ((%lt z c) (uni-bisect b c (%add mid 1) hi))
              (else 1)))))
(define (uni-table kind)                                           ; kind: gc, sc or scx
  (cond ((%eq? kind (quote gc)) (uni-memo (quote gc) (fn () (uni-put-ranges (tbl-new 64) UNI-GC-RANGES))))
        ((%eq? kind (quote sc)) (uni-memo (quote sc) (fn () (uni-put-ranges (tbl-new 256) UNI-SC-RANGES))))
        (else (uni-memo (quote scx) (fn () (uni-put-ranges (tbl-new 256) UNI-SCX-RANGES))))))
(define (uni-aliases kind)
  (if (%eq? kind (quote gc))
      (uni-memo (quote gc-alias) (fn () (uni-put-aliases (tbl-new 128) UNI-GC-ALIASES)))
      (uni-memo (quote sc-alias) (fn () (uni-put-aliases (tbl-new 256) UNI-SC-ALIASES)))))
(define (uni-set-block kind name)                                  ; the block of the value name (or an alias) of kind
  (let ((canon (tbl-get (uni-aliases kind) name name)))
    (tbl-get (uni-table kind) canon (uni-block (quote ())))))
(define (uni-prop-item neg name value)                             ; the class item of one \p{...}
  (let* ((n (%symbytes name)) (v (%symbytes value))
         (kind (cond ((%null? value) (quote gc))
                     ((case n ((General_Category gc) 1) (else 0)) (quote gc))
                     ((case n ((Script sc) 1) (else 0)) (quote sc))
                     (else (quote scx))))
         (key (if (%null? value) n v))
         (block (uni-set-block kind key)))
    (%cons (if neg (quote ntab) (quote tab)) block)))
(define (uni-bind x)                                               ; x with every (prop ...) item bound
  (cond ((%null? x) x)
        ((not (%eq? (%kind x) (quote list))) x)
        ((%eq? (%car x) (quote prop)) (uni-prop-item (%car (%cdr x)) (%car (%cdr (%cdr x))) (%car (%cdr (%cdr (%cdr x))))))
        (else (%cons (uni-bind (%car x)) (uni-bind (%cdr x))))))
