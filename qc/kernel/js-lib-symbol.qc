; js-lib-symbol.qc: the Symbol constructor, its registry (Symbol.for, Symbol.keyFor), the well-known symbols as
; its static data, and Symbol.prototype as rows. (install-symbol g) fills the global Symbol.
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
(define (this-symbol v) (if (jsym? v) v (if (cls? v (quote symbol)) (%load v 3) (throw-type (quote not-a-symbol)))))

; ---- the rows ----
(define (symbol-static-rows)
  (list (list (quote for) 1 (fn (this args nt) (sym-for (to-string (arg args 0)))))
        (list (quote keyFor) 1 (fn (this args nt) (sym-key-for (arg args 0))))))
; the well-known symbols: (name . symbol), read-only and not enumerable
(define (symbol-const-rows)
  (list (%cons (quote iterator) SYM-ITER) (%cons (quote asyncIterator) SYM-ASYNCITER)
        (%cons (quote toPrimitive) SYM-TOPRIM) (%cons (quote hasInstance) SYM-HASINST)
        (%cons (quote unscopables) SYM-UNSCOPABLES) (%cons (quote toStringTag) SYM-TOSTRINGTAG)
        (%cons (quote species) SYM-SPECIES) (%cons (quote isConcatSpreadable) SYM-CONCAT)
        (%cons (quote match) SYM-MATCH) (%cons (quote matchAll) SYM-MATCHALL)
        (%cons (quote replace) SYM-REPLACE) (%cons (quote search) SYM-SEARCH)
        (%cons (quote split) SYM-SPLIT) (%cons (quote dispose) SYM-DISPOSE)
        (%cons (quote asyncDispose) SYM-ASYNCDISPOSE)))
(define (def-consts o rows)
  (if (%null? rows) o (begin (def-data o (%car (%car rows)) (%cdr (%car rows)) 0) (def-consts o (%cdr rows)))))
(define (symbol-proto-rows)
  (list (list (quote toString) 0 (fn (this args nt) (symbol-text (this-symbol this))))
        (list (quote valueOf) 0 (fn (this args nt) (this-symbol this)))))

(define (install-symbol g)
  (let ((Sy (ctor g (quote Symbol) 0 SYMP (fn (this args nt) (sym-new nt (arg args 0))))))
    (begin
      (%store SYM-REG 0 (tbl-new 0))
      (%store SYM-REG 1 (tbl-new 0))
      (def-rows Sy (symbol-static-rows))
      (def-consts Sy (symbol-const-rows))
      (def-rows SYMP (symbol-proto-rows))
      (def-data SYMP SYM-TOPRIM (native "[Symbol.toPrimitive]" 1 (fn (this args nt) (this-symbol this))) 4)
      (def-data SYMP SYM-TOSTRINGTAG (quote Symbol) 4)
      (def-accessor SYMP (quote description) (native "get description" 0 (fn (this args nt) (%load (this-symbol this) 1))) (quote ()) 4)
      g)))
