; js-lib-symbol.qc: the Symbol constructor, its registry (Symbol.for, Symbol.keyFor), the well-known symbols as
; its static data, and Symbol.prototype as builtin rows. (install-symbol g) fills the global Symbol.
; The registry is two tables of lib/table.qc, held in SYM-REG: word 0 maps a key (a string) to its symbol,
; word 1 maps a registered symbol (by identity) back to its key. Both are hashed, so a lookup is one probe.

(define SYM-DISPOSE (mksym (quote Symbol.dispose)))
(define SYM-ASYNCDISPOSE (mksym (quote Symbol.asyncDispose)))
(define SYM-REG (%alloc 2))
(define (sym-keys) (%load SYM-REG 0))
(define (sym-names) (%load SYM-REG 1))
(define (sym-registered? s) (tbl-has? (sym-names) s))
; Symbol.for: the registered symbol of key k, made on first use
(define (sym-for k)
  (let ((hit (tbl-get (sym-keys) k (quote ()))))
    (if (%null? hit) (sym-register-new k) hit)))
(define (sym-register-new k)
  (let ((s (mksym k)))
    (begin (tbl-put! (sym-keys) k s) (tbl-put! (sym-names) s k) s)))
; Symbol.keyFor: the key of a registered symbol, undefined for any other
(define (sym-key-for s)
  (if (jsym? s) (tbl-get (sym-names) s (quote ())) (throw-type (quote keyFor-requires-symbol))))
; Symbol(desc): a fresh symbol; not a constructor
(define (sym-new nt desc)
  (if (%null? nt) (mksym (if (%null? desc) (quote ()) (to-string desc)))
      (throw-type (quote Symbol-is-not-a-constructor))))
; the text of a symbol's description, as Symbol(desc) for toString
(define (symbol-text s) (%symcat (%symcat (%symbytes (quote (83 121 109 98 111 108 40))) (let ((d (%load s 1))) (if (%null? d) EMPTY d))) (%symbytes (quote (41)))))

; ---- the rows: (bi NAME LENGTH THIS ARGS ALGO) (js-lib.qc) ----
(define (symbol-static-rows)
  (list (bi "for" 1 (quote any) (quote (str)) (fn (t k) (sym-for k)))
        (bi "keyFor" 1 (quote any) (quote (any)) (fn (t s) (sym-key-for s)))))
; the well-known symbols: (name . symbol), read-only and not enumerable
(define (symbol-const-rows)
  (list (list (quote iterator) SYM-ITER) (list (quote asyncIterator) SYM-ASYNCITER)
        (list (quote toPrimitive) SYM-TOPRIM) (list (quote hasInstance) SYM-HASINST)
        (list (quote unscopables) SYM-UNSCOPABLES) (list (quote toStringTag) SYM-TOSTRINGTAG)
        (list (quote species) SYM-SPECIES) (list (quote isConcatSpreadable) SYM-CONCAT)
        (list (quote match) SYM-MATCH) (list (quote matchAll) SYM-MATCHALL)
        (list (quote replace) SYM-REPLACE) (list (quote search) SYM-SEARCH)
        (list (quote split) SYM-SPLIT) (list (quote dispose) SYM-DISPOSE)
        (list (quote asyncDispose) SYM-ASYNCDISPOSE)))
(define (symbol-proto-rows)
  (list (bi "toString" 0 (quote symbol) (quote ()) (fn (t) (symbol-text t)))
        (bi "valueOf" 0 (quote symbol) (quote ()) (fn (t) t))))

(define (install-symbol g)
  (let ((Sy (ctor g (quote Symbol) 0 SYMP (fn (this args nt) (sym-new nt (arg args 0))))))
    (begin
      (%store SYM-REG 0 (tbl-new 0))
      (%store SYM-REG 1 (tbl-new 0))
      (def-builtins Sy (symbol-static-rows))
      (def-consts Sy (symbol-const-rows))
      (def-builtins SYMP (symbol-proto-rows))
      ; the well-known keys are not plain names, so these two take the row's run without a name
      (def-data SYMP SYM-TOPRIM (native "[Symbol.toPrimitive]" 1 (bi-run (quote symbol) (quote (any)) (fn (t h) t))) 4)
      (def-data SYMP SYM-TOSTRINGTAG (quote Symbol) 4)
      (def-accessor SYMP (quote description) (native "get description" 0 (bi-run (quote symbol) (quote ()) (fn (t) (%load t 1)))) (quote ()) 4)
      g)))
