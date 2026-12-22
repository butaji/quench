; js-lib-intl-display.qc: Intl.DisplayNames on the kernel (ECMA-402), over the core in js-lib-intl.qc.
; The English names are rows of js-lib-intl-display-data.qc, read once per realm into a hash table keyed "TYPE-CODE".
; Slots (intl-slot): locale, style, type, fallback, languageDisplay (only for type language).

(define (install-intl-display I)
  (let* ((avail (tbl-set-of (list "en")))
         (dn-names (dn-table (dn-rows) (tbl-new 0)))
         (P (plain-object))
         (C (ctor I (quote DisplayNames) 2 P (fn (this args nt) (dn-construct avail P nt (arg args 0) (arg args 1))))))
    (begin
      (def-data P SYM-TOSTRINGTAG "Intl.DisplayNames" 4)
      (def-rows P (list (list (quote of) 1 (fn (this args nt) (dn-of dn-names this (arg args 0))))
                        (list (quote resolvedOptions) 0 (fn (this args nt) (dn-resolved this)))))
      (def-rows C (list (list (quote supportedLocalesOf) 1 (fn (this args nt) (intl-supported-of avail (arg args 0) (arg args 1))))))
      I)))

; the names table: rows (TYPE CODE NAME) become key "TYPE-CODE" with the name as value
(define (dn-table rows t)
  (if (%null? rows) t
      (let ((r (%car rows)))
        (begin (tbl-put! t (intl-join (list (%car r) (%car (%cdr r)))) (%car (%cdr (%cdr r))))
               (dn-table (%cdr rows) t)))))

; ---- the brand check and the constructor ----
(define (dn-check this)
  (if (intl-branded this (quote intl-display-names)) this (throw-type (quote receiver-not-display-names))))
(define (dn-construct avail P nt locales opts)
  (if (%null? nt) (throw-type (quote display-names-requires-new))
      (let ((o (intl-make (proto-from nt P) (quote intl-display-names))))
        (dn-init! o avail (intl-canon-list locales) (dn-options opts)))))
; GetOptionsObject: undefined gives an empty bag with no prototype; an object is itself; else TypeError
(define (dn-options o)
  (if (if (%null? o) #t (obj? o)) (intl-options o) (throw-type (quote options-not-object))))
; the options are read in the spec's order: localeMatcher, the locale, style, type, fallback, languageDisplay
(define (dn-init! o avail req opts)
  (begin
    (intl-get-option opts "localeMatcher" (quote string) (quote ("lookup" "best fit")) "best fit")
    (let* ((loc (intl-rec-locale (intl-resolve avail req opts (quote ()))))
           (style (intl-get-option opts "style" (quote string) (quote ("long" "short" "narrow")) "long"))
           (type (dn-type-of opts))
           (fallback (intl-get-option opts "fallback" (quote string) (quote ("code" "none")) "code"))
           (ld (dn-language-display opts type)))
      (begin
        (intl-slot! o (quote locale) loc)
        (intl-slot! o (quote style) style)
        (intl-slot! o (quote type) type)
        (intl-slot! o (quote fallback) fallback)
        (intl-slot! o (quote languageDisplay) ld)
        o))))
; the type is required: an undefined type is a TypeError
(define (dn-type-of opts)
  (let ((t (intl-get-option opts "type" (quote string) (quote ("language" "region" "script" "currency" "calendar" "dateTimeField")) (quote ()))))
    (if (%null? t) (throw-type (quote display-names-type-required)) t)))
(define (dn-language-display opts type)
  (if (%eq? type (quote language))
      (intl-get-option opts "languageDisplay" (quote string) (quote ("dialect" "standard")) "dialect")
      (quote ())))

; ---- resolvedOptions: locale, style, type, fallback, and languageDisplay for type language ----
(define (dn-resolved this)
  (let* ((self (dn-check this)) (o (plain-object)) (type (intl-slot self (quote type))))
    (begin
      (def-data o (quote locale) (intl-slot self (quote locale)) 7)
      (def-data o (quote style) (intl-slot self (quote style)) 7)
      (def-data o (quote type) type 7)
      (def-data o (quote fallback) (intl-slot self (quote fallback)) 7)
      (if (%eq? type (quote language)) (def-data o (quote languageDisplay) (intl-slot self (quote languageDisplay)) 7) 0)
      o)))

; ---- of: canonicalize the code for its type, then its English name or the fallback ----
(define (dn-of names this arg0)
  (let* ((o (dn-check this)) (type (intl-slot o (quote type)))
         (canon (dn-canon names type (to-string arg0))))
    (dn-name names o type canon)))
(define (dn-name names o type canon)
  (let ((name (tbl-get names (intl-join (list type canon)) (quote ()))))
    (if (%null? name)
        (if (%eq? (intl-slot o (quote fallback)) (quote code)) canon (quote ()))
        name)))
(define (dn-canon names type s)
  (case type
    ((region) (dn-region s))
    ((script) (dn-script s))
    ((currency) (dn-currency s))
    ((calendar) (dn-calendar s))
    ((dateTimeField) (dn-field names s))
    (else (dn-language s))))
(define (dn-region s)
  (let ((n (%byte-len s)))
    (cond ((%eq? n 2) (if (intl-all? s intl-alpha?) (intl-upper s) (throw-range (quote invalid-region-code))))
          ((%eq? n 3) (if (intl-all? s intl-digit?) s (throw-range (quote invalid-region-code))))
          (else (throw-range (quote invalid-region-code))))))
(define (dn-script s)
  (if (if (%eq? (%byte-len s) 4) (intl-all? s intl-alpha?) #f) (intl-title s) (throw-range (quote invalid-script-code))))
(define (dn-currency s)
  (if (if (%eq? (%byte-len s) 3) (intl-all? s intl-alpha?) #f) (intl-upper s) (throw-range (quote invalid-currency-code))))
; a unicode type: one or more segments of 3 to 8 alphanumerics, dash-separated; canonical is lowercase
(define (dn-calendar s)
  (if (dn-type-seq? (intl-split s)) (intl-lower s) (throw-range (quote invalid-calendar-code))))
(define (dn-type-seq? segs)
  (cond ((%null? segs) #t)
        ((dn-type-seg? (%car segs)) (dn-type-seq? (%cdr segs)))
        (else #f)))
(define (dn-type-seg? t) (if (intl-all? t intl-alnum?) (intl-in-range? (%byte-len t) 3 8) #f))
(define (dn-field names s)
  (if (tbl-has? names (intl-join (list "dateTimeField" s))) s (throw-range (quote invalid-datetime-field))))
; a unicode_language_id: a canonical tag with no extension and no private use (no singleton subtag)
(define (dn-language s)
  (let* ((c (intl-canon-tag s)) (subs (intl-split c)))
    (if (dn-no-singleton? subs)
        c
        (throw-range (quote invalid-language-code)))))
(define (dn-no-singleton? subs)
  (cond ((%null? subs) #t)
        ((%eq? (%byte-len (%car subs)) 1) #f)
        (else (dn-no-singleton? (%cdr subs)))))
