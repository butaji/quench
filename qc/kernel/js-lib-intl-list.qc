; js-lib-intl-list.qc: Intl.ListFormat on the kernel (ECMA-402), over the core in js-lib-intl.qc.
; The patterns are rows of js-lib-intl-list-data.qc, read once at install into LF-CELL: slot 0 the prototype,
; slot 1 the available-locales table, slot 2 the pattern table keyed "LANG-TYPE-STYLE".
(define LF-CELL (%alloc 3))

(define (install-intl-list I)
  (let* ((lfp (plain-object)) (F (ctor I (quote ListFormat) 0 lfp lf-ctor)))
    (begin
      (lf-init! lfp)
      (def-rows F (list (list (quote supportedLocalesOf) 1 lf-supported)))
      (def-rows lfp (list (list (quote format) 1 lf-format) (list (quote formatToParts) 1 lf-format-to-parts)
                          (list (quote resolvedOptions) 0 lf-resolved-options)))
      (def-data lfp SYM-TOSTRINGTAG "Intl.ListFormat" 4)
      I)))
(define (lf-init! lfp)
  (begin (%store LF-CELL 0 lfp)
         (%store LF-CELL 1 (tbl-set-of (lf-langs)))
         (%store LF-CELL 2 (lf-pattern-table (lf-rows) (tbl-new 0)))
         0))
(define (lf-pattern-table rows t)
  (if (%null? rows) t
      (let ((r (%car rows)))
        (begin (tbl-put! t (intl-join (list (%car r) (%car (%cdr r)) (%car (%cdr (%cdr r))))) (lf-pattern-of r))
               (lf-pattern-table (%cdr rows) t)))))
; a row's pattern: (PAIR MIDDLE END)
(define (lf-pattern-of r) (%cdr (%cdr (%cdr r))))

; ---- the constructor: NewTarget, locales, options (in the spec's order), then the slots ----
(define (lf-ctor this args nt)
  (if (%null? nt) (throw-type (quote constructor-requires-new))
      (let* ((proto (proto-from nt (%load LF-CELL 0)))
             (locales (intl-canon-list (arg args 0)))
             (opts (lf-options (arg args 1)))
             (matcher (intl-get-option opts "localeMatcher" (quote string) (quote ("lookup" "best fit")) "best fit"))
             (r (intl-resolve (%load LF-CELL 1) locales opts (quote ())))
             (type (intl-get-option opts "type" (quote string) (quote ("conjunction" "disjunction" "unit")) "conjunction"))
             (style (intl-get-option opts "style" (quote string) (quote ("long" "short" "narrow")) "long"))
             (o (intl-make proto (quote intl-listformat))))
        (begin (intl-slot! o (quote locale) (intl-rec-locale r))
               (intl-slot! o (quote type) type)
               (intl-slot! o (quote style) style)
               (intl-slot! o (quote pattern) (lf-pattern (intl-rec-locale r) type style))
               o))))
; GetOptionsObject: undefined gives an empty bag with no prototype; an object is itself; else TypeError
(define (lf-options o)
  (if (if (%null? o) #t (obj? o)) (intl-options o) (throw-type (quote options-not-object))))
; the pattern of the locale's language, else English
(define (lf-pattern loc type style)
  (let ((tbl (%load LF-CELL 2)) (lang (%car (intl-split loc))))
    (let ((key (intl-join (list lang type style))))
      (if (tbl-has? tbl key) (tbl-get tbl key (quote ()))
          (tbl-get tbl (intl-join (list "en" type style)) (quote ()))))))

; supportedLocalesOf: the locales with a pattern, as a JS array
(define (lf-supported this args nt) (intl-supported-of (%load LF-CELL 1) (arg args 0) (arg args 1)))

; ---- the instance methods ----
(define (lf-this this)
  (if (intl-branded this (quote intl-listformat)) this (throw-type (quote incompatible-receiver))))
(define (lf-format this args nt)
  (lf-cat (map lf-value (lf-parts-of (lf-this this) (arg args 0)))))
(define (lf-format-to-parts this args nt)
  (mkarray (map lf-part-object (lf-parts-of (lf-this this) (arg args 0)))))
(define (lf-resolved-options this args nt)
  (let ((o (plain-object)) (self (lf-this this)))
    (begin (def-data o (quote locale) (intl-slot self (quote locale)) 7)
           (def-data o (quote type) (intl-slot self (quote type)) 7)
           (def-data o (quote style) (intl-slot self (quote style)) 7)
           o)))

; StringListFromIterable: undefined gives no items; a non-string item closes the iterator and throws
(define (lf-items v)
  (if (%null? v) (quote ()) (lf-collect (get-iterator v) (quote ()))))
(define (lf-collect rec acc)
  (let ((v (iter-step rec #f)))
    (cond ((%eq? v DONE) (rev acc))
          ((str? v) (lf-collect rec (%cons v acc)))
          (else (begin (iter-close-quiet rec #f) (throw-type (quote iterable-not-string)))))))

; the parts of a list: element, literal, element ...; the separator depends on the count and the position
(define (lf-parts-of this v)
  (let ((items (lf-items v)) (pat (intl-slot this (quote pattern))))
    (lf-walk items 0 (lf-len items 0) pat (quote ()))))
(define (lf-walk xs i n pat acc)
  (if (%null? xs) (rev acc)
      (let ((acc2 (if (%eq? i 0) acc (%cons (lf-pair (quote literal) (lf-sep i n pat)) acc))))
        (lf-walk (%cdr xs) (%add i 1) n pat (%cons (lf-pair (quote element) (%car xs)) acc2)))))
(define (lf-sep i n pat)
  (cond ((%eq? n 2) (%car pat))
        ((%eq? i (%sub n 1)) (%car (%cdr (%cdr pat))))
        (else (%car (%cdr pat)))))
(define (lf-len xs n) (if (%null? xs) n (lf-len (%cdr xs) (%add n 1))))
(define (lf-pair a b) (%cons a (%cons b (quote ()))))
(define (lf-value p) (%car (%cdr p)))
(define (lf-part-object p)
  (let ((o (plain-object)))
    (begin (def-data o (quote type) (%car p) 7)
           (def-data o (quote value) (lf-value p) 7)
           o)))

; the concatenation of strings, built once: bytes are consed from the back, so no string is copied twice
(define (lf-cat strs) (%symbytes (lf-cat-go (rev strs) (quote ()))))
(define (lf-cat-go rs acc) (if (%null? rs) acc (lf-cat-go (%cdr rs) (lf-bytes-back (%car rs) (%sub (%byte-len (%car rs)) 1) acc))))
(define (lf-bytes-back s i acc) (if (%lt i 0) acc (lf-bytes-back s (%sub i 1) (%cons (%symbyte s i) acc))))
