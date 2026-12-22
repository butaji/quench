; js-lib-intl.qc: the ECMA-402 core every Intl service uses (locale tags, option reading, locale resolution,
; internal slots) and the global Intl object. Strings are symbols of UTF-8 bytes; subtags are symbols too.
; Tables are hash tables (lib/table.qc), built once from the rows of js-lib-intl-data.qc at load time.

(define (intl-default-locale) "en-US")

; ---- static tables, built once at load ----
(define (intl-rows-table rows) (intl-fill-table (tbl-new 0) rows))
(define (intl-fill-table t rows)
  (if (%null? rows) t (begin (tbl-put! t (%car (%car rows)) (%car (%cdr (%car rows)))) (intl-fill-table t (%cdr rows)))))
(define INTL-GF-TABLE (intl-fill-table (intl-rows-table (intl-gf-rows-a)) (intl-gf-rows-b)))
(define INTL-BAD-TABLE (tbl-set-of (intl-bad-rows)))
(define INTL-VALUES-TABLE (intl-rows-table (intl-value-rows)))

; ---- character classes on byte codes (#t or #f) ----
(define (intl-alpha? c) (if (%lt c 65) #f (if (%lt c 91) #t (if (%lt c 97) #f (%lt c 123)))))
(define (intl-digit? c) (if (%lt c 48) #f (%lt c 58)))
(define (intl-alnum? c) (if (intl-alpha? c) #t (intl-digit? c)))
(define (intl-lower-code c) (if (intl-alpha? c) (if (%lt c 97) (%add c 32) c) c))
(define (intl-upper-code c) (if (intl-alpha? c) (if (%lt c 97) c (%sub c 32)) c))
(define (intl-all? s p) (intl-all-go s p 0 (%byte-len s)))
(define (intl-all-go s p i n) (if (%eq? i n) #t (if (p (%symbyte s i)) (intl-all-go s p (%add i 1) n) #f)))
(define (intl-in-range? n lo hi) (if (%lt n lo) #f (if (%lt hi n) #f #t)))

; ---- case, joins and splits of subtags ----
(define (intl-lower s) (%symbytes (map intl-lower-code (str-codes s 0))))
(define (intl-upper s) (%symbytes (map intl-upper-code (str-codes s 0))))
(define (intl-title s) (%symbytes (%cons (intl-upper-code (%car (str-codes s 0))) (map intl-lower-code (%cdr (str-codes s 0))))))
(define (intl-join xs)
  (cond ((%null? xs) EMPTY)
        ((%null? (%cdr xs)) (%car xs))
        (else (%symcat (%symcat (%car xs) "-") (intl-join (%cdr xs))))))
(define (intl-split s) (intl-split-go s 0 (quote ()) (quote ())))
(define (intl-split-go s i cur acc)
  (let ((c (%symbyte s i)))
    (cond ((%lt c 0) (rev (%cons (%symbytes (rev cur)) acc)))
          ((%eq? c 45) (intl-split-go s (%add i 1) (quote ()) (%cons (%symbytes (rev cur)) acc)))
          (else (intl-split-go s (%add i 1) (%cons c cur) acc)))))

; ---- validation and canonical case of one tag ----
; The language subtag: alpha{2,3} or alpha{5,8}.
(define (intl-lang-ok? t)
  (let ((n (%byte-len t)))
    (if (intl-all? t intl-alpha?) (if (intl-in-range? n 2 3) #t (intl-in-range? n 5 8)) #f)))
; The subtags after the language. rank: 0 before script, 1 after script, 2 after region, 3 in variants,
; 4 in an extension, 5 in private use. cnt: -1 outside an extension, >= 0 subtags of the open extension,
; -2 in private use with none yet, -3 in private use with some. singles: a table of the singletons seen.
; out: the canonical subtags, reversed. Returns the subtags in order, or -1 when the tag is invalid.
(define (intl-rest subs rank cnt singles out)
  (if (%null? subs) (if (intl-ext-ok? cnt) (rev out) -1)
      (let* ((t (%car subs)) (n (%byte-len t)))
        (cond ((%lt cnt -1) (intl-private subs cnt singles out))
              ((%eq? n 1) (intl-singleton subs singles cnt out))
              ((%le 0 cnt) (intl-ext-subtag subs rank cnt singles out))
              (else (intl-main-subtag subs rank singles out))))))
(define (intl-ext-ok? cnt) (if (%eq? cnt 0) #f (if (%eq? cnt -2) #f #t)))
(define (intl-private subs cnt singles out)
  (let ((t (%car subs)))
    (if (if (intl-all? t intl-alnum?) (intl-in-range? (%byte-len t) 1 8) #f)
        (intl-rest (%cdr subs) 5 -3 singles (%cons (intl-lower t) out))
        -1)))
(define (intl-singleton subs singles cnt out)
  (let* ((c (intl-lower-code (%symbyte (%car subs) 0))) (t (intl-lower (%car subs))))
    (if (if (%eq? cnt 0) #t (tbl-has? singles c)) -1
        (begin (tbl-put! singles c #t)
               (if (%eq? c 120) (intl-rest (%cdr subs) 5 -2 singles (%cons t out))
                   (intl-rest (%cdr subs) 4 0 singles (%cons t out)))))))
(define (intl-ext-subtag subs rank cnt singles out)
  (let ((t (%car subs)))
    (if (if (intl-all? t intl-alnum?) (intl-in-range? (%byte-len t) 2 8) #f)
        (intl-rest (%cdr subs) rank (%add cnt 1) singles (%cons (intl-lower t) out))
        -1)))
(define (intl-main-subtag subs rank singles out)
  (let* ((t (%car subs)) (n (%byte-len t)))
    (cond ((if (%eq? n 4) (if (intl-all? t intl-alpha?) (%eq? rank 0) #f) #f)
           (intl-rest (%cdr subs) 1 -1 singles (%cons (intl-title t) out)))
          ((if (%eq? rank 0) #t (%eq? rank 1)) (intl-region-or-variant subs rank singles out))
          ((intl-variant? t) (intl-variant-step subs singles out))
          (else -1))))
(define (intl-region-or-variant subs rank singles out)
  (let* ((t (%car subs)) (n (%byte-len t)))
    (cond ((if (%eq? n 2) (intl-all? t intl-alpha?) #f) (intl-rest (%cdr subs) 2 -1 singles (%cons (intl-upper t) out)))
          ((if (%eq? n 3) (intl-all? t intl-digit?) #f) (intl-rest (%cdr subs) 2 -1 singles (%cons t out)))
          ((intl-variant? t) (intl-variant-step subs singles out))
          (else -1))))
; a variant once (a repeated one is a RangeError: -1); variant strings never collide with the int singleton keys
(define (intl-variant-step subs singles out)
  (let ((k (intl-lower (%car subs)))) (if (tbl-has? singles k) -1 (begin (tbl-put! singles k #t) (intl-rest (%cdr subs) 3 -1 singles (%cons k out))))))
(define (intl-variant? t)
  (let ((n (%byte-len t)))
    (if (intl-all? t intl-alnum?)
        (if (intl-in-range? n 5 8) #t
            (if (%eq? n 4) (intl-digit? (%symbyte t 0)) #f))
        #f)))

; CanonicalizeUnicodeLocaleId for one tag: a string, or RangeError when the tag is not well formed.
(define (intl-canon-tag s)
  (let ((low (intl-lower s)))
    (cond ((tbl-has? INTL-BAD-TABLE low) (throw-range (quote invalid-language-tag)))
          ((tbl-has? INTL-GF-TABLE low) (tbl-get INTL-GF-TABLE low EMPTY))
          (else (intl-canon-subtags (intl-split s))))))
(define (intl-canon-subtags subs)
  (if (%null? subs) (throw-range (quote invalid-language-tag))
      (if (intl-lang-ok? (%car subs))
          (let ((r (intl-rest (%cdr subs) 0 -1 (tbl-new 0) (list1 (intl-lower (%car subs))))))
            (if (int? r) (throw-range (quote invalid-language-tag)) (intl-join r)))
          (throw-range (quote invalid-language-tag)))))

; ---- CanonicalizeLocaleList: a QC list of canonical tags, unique, in order ----
(define (intl-canon-list locales)
  (cond ((%null? locales) (quote ()))
        ((%eq? locales NULL) (throw-type (quote locales-is-null)))
        ((str? locales) (list1 (intl-canon-tag locales)))
        ((cls? locales (quote intl-locale)) (list1 (intl-slot locales (quote tag))))
        (else (intl-canon-object (to-object locales)))))
(define (intl-canon-object o)
  (let ((n (intl-length o)))
    (intl-canon-walk o 0 n (tbl-new 0) (quote ()))))
; ToLength of the length property; to-length itself does not take an infinite length
(define (intl-length o)
  (let ((n (to-integer (js-get o (quote length)))))
    (cond ((not (int? n)) (if (%flt n 0.0) 0 9007199254740991))
          ((%lt n 0) 0)
          ((%lt 9007199254740991 n) 9007199254740991)
          (else n))))
(define (intl-canon-walk o i n seen acc)
  (if (%le n i) (rev acc)
      (if (js-has o i)
          (let* ((v (js-get o i)) (tag (intl-canon-element v)))
            (if (tbl-has? seen tag) (intl-canon-walk o (%add i 1) n seen acc)
                (begin (tbl-put! seen tag #t) (intl-canon-walk o (%add i 1) n seen (%cons tag acc)))))
          (intl-canon-walk o (%add i 1) n seen acc))))
(define (intl-canon-element v)
  (cond ((str? v) (intl-canon-tag v))
        ((cls? v (quote intl-locale)) (intl-slot v (quote tag)))
        ((obj? v) (intl-canon-tag (to-string v)))
        (else (throw-type (quote locale-not-string-or-object)))))

; ---- option bags ----
(define (intl-options opts)
  (cond ((%null? opts) (mkobj NULL (quote object) (quote ())))
        (else (to-object opts))))
; GetOption: a boolean (kind boolean) or a string from values (() for any string); fallback when undefined
(define (intl-get-option o name kind values fallback)
  (let ((v (js-get o name)))
    (cond ((%null? v) fallback)
          ((%eq? kind (quote boolean)) (bool (truthy? v)))
          (else (intl-check-value name (to-string v) values)))))
(define (intl-check-value name s values)
  (if (%null? values) s
      (if (mem? s values) s (throw-range (quote option-value-out-of-range)))))
; GetNumberOption: an integer in [min, max] (floored), or fallback when undefined
(define (intl-get-number-option o name mn mx fallback)
  (let ((v (js-get o name)))
    (if (%null? v) fallback
        (let ((x (to-number v)))
          (if (if (nan? x) #t (if (%eq? (js-lt x mn) #t) #t (%eq? (js-lt mx x) #t))) (throw-range (quote option-number-out-of-range))
              (to-integer x))))))

; ---- locale resolution: lookup (strip the unicode extension, then drop subtags until a match) ----
; a record block: slot 0 the locale, slot 1 a table of the resolved unicode-extension values
(define (intl-record loc kv) (let ((r (%alloc 2))) (begin (%store r 0 loc) (%store r 1 kv) r)))
(define (intl-rec-locale r) (%load r 0))
(define (intl-rec-kv r) (%load r 1))
; the subtags before the first singleton
(define (intl-base-subtags subs)
  (if (%null? subs) (quote ())
      (if (%eq? (%byte-len (%car subs)) 1) (quote ()) (%cons (%car subs) (intl-base-subtags (%cdr subs))))))
(define (intl-match? avail subs)
  (cond ((%null? subs) #f)
        ((tbl-has? avail (intl-join subs)) #t)
        (else (intl-match? avail (intl-drop-last subs)))))
(define (intl-drop-last subs)
  (if (%null? (%cdr subs)) (quote ()) (%cons (%car subs) (intl-drop-last (%cdr subs)))))
(define (intl-match-of avail tag) (intl-match? avail (intl-base-subtags (intl-split tag))))
; the first requested tag with a match, or () when none
(define (intl-first-match avail requested)
  (cond ((%null? requested) (quote ()))
        ((intl-match-of avail (%car requested)) (%car requested))
        (else (intl-first-match avail (%cdr requested)))))
; the unicode extension's key -> value table of a canonical tag's subtags (a bare key gives "true")
(define (intl-ext-values subs) (intl-ext-pairs (intl-after-u subs) (tbl-new 0) (quote ()) (quote ())))
(define (intl-after-u subs)
  (cond ((%null? subs) (quote ()))
        ((%eq? (%byte-len (%car subs)) 1) (if (%eq? (%symbyte (%car subs) 0) 117) (%cdr subs) (quote ())))
        (else (intl-after-u (%cdr subs)))))
; keys are subtags of length 2; the values of a key are the subtags of length 3 to 8 that follow it
(define (intl-ext-pairs subs kv key vals)
  (cond ((%null? subs) (intl-ext-flush kv key vals))
        ((%eq? (%byte-len (%car subs)) 1) (intl-ext-flush kv key vals))
        ((%eq? (%byte-len (%car subs)) 2) (intl-ext-pairs (%cdr subs) (intl-ext-flush kv key vals) (%car subs) (quote ())))
        (else (intl-ext-pairs (%cdr subs) kv key (%cons (%car subs) vals)))))
(define (intl-ext-flush kv key vals)
  (cond ((%null? key) kv)
        ((%null? vals) (begin (tbl-put! kv key "true") kv))
        (else (begin (tbl-put! kv key (intl-join (rev vals))) kv))))
(define (intl-resolve avail requested opts relevant)
  (let ((tag (intl-first-match avail requested)))
    (let ((base (if (%null? tag) (intl-default-locale) tag)))
      (intl-record base (intl-kv-pick (intl-ext-values (intl-split base)) opts relevant (tbl-new 0))))))
; relevant keys: an option of the caller wins over the tag's own unicode extension value
(define (intl-kv-pick kv opts keys out)
  (if (%null? keys) out
      (let ((v (intl-kv-value kv opts (%car keys))))
        (intl-kv-pick kv opts (%cdr keys) (if (%null? v) out (begin (tbl-put! out (%car keys) v) out))))))
(define (intl-kv-value kv opts key)
  (let ((o (js-get opts key)))
    (if (%null? o) (tbl-get kv key (quote ())) (to-string o))))

; supportedLocalesOf: the canonical tags that have a match, as a JS array
(define (intl-supported-of avail locales opts)
  (let ((o (intl-options opts)))
    (begin (intl-get-option o "localeMatcher" (quote string) (quote ("lookup" "best fit")) (quote ()))
           (mkarray (keep (fn (tag) (intl-match-of avail tag)) (intl-canon-list locales))))))

; supportedValuesOf: the sorted values of key, or RangeError
(define (intl-values-of key)
  (let ((v (tbl-get INTL-VALUES-TABLE key #f)))
    (if (%eq? v #f) (throw-range (quote invalid-key)) v)))

; ---- internal slots: a brand and a table of slots (obj-data) ----
(define (intl-make proto brand) (mkobj proto brand (tbl-new 0)))
(define (intl-slot o key) (tbl-get (obj-data o) key (quote ())))
(define (intl-slot! o key v) (begin (tbl-put! (obj-data o) key v) v))
(define (intl-branded o brand) (cls? o brand))
; the brand check of a receiver: every service's this-check is this one helper (rows pass any and check here)
(define (intl-this-of o brand) (if (intl-branded o brand) o (throw-type (quote incompatible-receiver))))

; ---- the global Intl object ----
(define (install-intl g)
  (let ((I (plain-object)))
    (begin
      (def-data g (quote Intl) I 5)
      (def-data I SYM-TOSTRINGTAG "Intl" 4)
      (def-builtins I (list (bi (quote getCanonicalLocales) 1 (quote any) (quote (any)) (fn (t a) (mkarray (intl-canon-list a))))
                            (bi (quote supportedValuesOf) 1 (quote any) (quote (str)) (fn (t k) (mkarray (intl-values-of k))))))
      (install-intl-services I)
      I)))
; each service file (js-lib-intl-SERVICE.qc) installs its constructor on Intl
(define (install-intl-services I)
  (begin (install-intl-locale I) (install-intl-collator I) (install-intl-plural I) (install-intl-list I) (install-intl-number I) (install-intl-datetime I) (install-intl-display I) (install-intl-relative I) (install-intl-segmenter I) (install-intl-duration I) I))
