; js-lib-regexp.qc: RegExp on the kernel: the constructor, RegExp.prototype (exec, test, toString, the flag and source
; getters) and the matcher over re.qc. A RegExp object's data is the block [PROG, SOURCE, FLAGS, BITS]: PROG the parsed
; pattern (NODE . NCAPS) of js-regex-parse, SOURCE and FLAGS its text, BITS its flags as RXF- bits. lastIndex is an
; own data property, as the spec has it. Strings are symbols of bytes, so indexes are byte indexes (as in js-lib-string).

(define RXP (mkobj OBJP (quote object) (quote ())))
(define RXD-PROG 0) (define RXD-SRC 1) (define RXD-FLAGS 2) (define RXD-BITS 3)
(define RXF-G 1) (define RXF-I 2) (define RXF-M 4) (define RXF-S 8) (define RXF-U 16) (define RXF-V 32) (define RXF-Y 64) (define RXF-D 128)

; ---- flags: the letters as bits, and the canonical order dgimsuvy ----
(define (rx-letter-bit c)
  (cond ((%eq c 103) RXF-G) ((%eq c 105) RXF-I) ((%eq c 109) RXF-M) ((%eq c 115) RXF-S)
        ((%eq c 117) RXF-U) ((%eq c 118) RXF-V) ((%eq c 121) RXF-Y) ((%eq c 100) RXF-D) (else 0)))
(define (rx-bits-of cs acc) (if (%null? cs) acc (rx-bits-of (%cdr cs) (%or acc (rx-letter-bit (%car cs))))))
(define (rx-has bits f) (if (%eq (%and bits f) 0) 0 1))
(define (rx-add-if bits f c acc) (if (%eq (%and bits f) 0) acc (%cons c acc)))
(define (rx-canon bits)                                            ; the flags getter's string
  (%symbytes (rev (rx-add-if bits RXF-Y 121 (rx-add-if bits RXF-V 118 (rx-add-if bits RXF-U 117
              (rx-add-if bits RXF-S 115 (rx-add-if bits RXF-M 109 (rx-add-if bits RXF-I 105
              (rx-add-if bits RXF-G 103 (rx-add-if bits RXF-D 100 (quote ()))))))))))))

; ---- creating: the pattern is parsed once for each RegExp object made ----
(define (rx-text-bytes s i) (let ((c (%symbyte s i))) (if (%lt c 0) (quote ()) (%cons c (rx-text-bytes s (%add i 1))))))
(define (regexp-compile src fl)                                    ; (NODE . NCAPS), or a SyntaxError
  (let ((r (js-regex-parse (rx-text-bytes src 0) (rx-text-bytes fl 0))))
    (if (%eq? (%car r) (quote error)) (throw-syntax (%cdr r)) r)))
(define (regexp-make proto src fl)
  (let* ((d (%alloc 4)) (o (mkobj proto (quote regexp) d)))
    (begin (%store d RXD-PROG (regexp-compile src fl)) (%store d RXD-SRC src) (%store d RXD-FLAGS fl)
           (%store d RXD-BITS (rx-bits-of (rx-text-bytes fl 0) 0))
           (def-data o (quote lastIndex) 0 1)
           o)))
(define (REGEXP-NEW p f) (regexp-make RXP p f))                    ; a literal: its source and flags text
(define (regexp-init-args pat fl)                                  ; (SOURCE . FLAGS) of a RegExp(pattern, flags) call
  (if (cls? pat (quote regexp))
      (let ((d (%load pat 3))) (%cons (%load d RXD-SRC) (if (%null? fl) (%load d RXD-FLAGS) (to-string fl))))
      (%cons (if (%null? pat) EMPTY (to-string pat)) (if (%null? fl) EMPTY (to-string fl)))))
(define (regexp-ctor this args nt)
  (let* ((pat (arg args 0)) (fl (arg args 1)))
    (if (if (%null? nt) (if (cls? pat (quote regexp)) (%null? fl) #f) #f)
        pat
        (let ((sf (regexp-init-args pat fl)))
          (regexp-make (if (%null? nt) RXP (proto-from nt RXP)) (%car sf) (%cdr sf))))))

; ---- the matcher: RegExpBuiltinExec on a RegExp object and a string ----
(define (rx-this v) (if (cls? v (quote regexp)) v (throw-type (quote not-a-regexp))))
(define (rx-cap-text s v) (if (%null? v) (quote ()) (tsub s (%car v) (%cdr v))))   ; v: (START . END), or unset
(define (rx-texts b s caps i n)                                    ; block word i-1 = the text of group i
  (if (%null? caps) b (begin (%store b (%sub i 1) (rx-cap-text s (%car caps))) (rx-texts b s (%cdr caps) (%add i 1) n))))
(define (rx-block-list b i n) (if (%lt i n) (%cons (%load b i) (rx-block-list b (%add i 1) n)) (quote ())))
(define (rx-names prog) (%car (%cdr (%car prog))))                 ; the (SYMBOL . GROUP) alist of the NODE
(define (rx-groups b names)
  (if (%null? names) (quote ())
      (let ((o (mkobj NULL (quote object) (quote ())))) (rx-def-names o b names))))
(define (rx-def-names o b names)
  (if (%null? names) o
      (begin (def-data o (%car (%car names)) (%load b (%sub (%cdr (%car names)) 1)) 7) (rx-def-names o b (%cdr names)))))
; the match array of a match (START END CAPS) of prog on s
(define (rx-match-array s m prog)
  (let* ((n (%cdr prog)) (b (rx-texts (%alloc (if (%eq n 0) 1 n)) s (%car (%cdr (%cdr m))) 1 n))
         (a (mkarray (%cons (tsub s (%car m) (%car (%cdr m))) (rx-block-list b 0 n)))))
    (begin (def-data a (quote index) (%car m) 7) (def-data a (quote input) s 7)
           (def-data a (quote groups) (rx-groups b (rx-names prog)) 7)
           a)))
(define (regexp-no-match r bits)                                   ; a failure: lastIndex 0 when global or sticky
  (begin (if (rx-has bits (%or RXF-G RXF-Y)) (js-put r (quote lastIndex) 0 #t) 0) NULL))
(define (regexp-builtin-exec r s)
  (let* ((d (%load r 3)) (bits (%load d RXD-BITS)) (prog (%load d RXD-PROG))
         (li (to-length (js-get r (quote lastIndex))))
         (start (if (rx-has bits (%or RXF-G RXF-Y)) li 0)))
    (if (%lt (tlen s) start) (regexp-no-match r bits)
        (let ((m (re-exec prog s start (rx-has bits RXF-Y))))
          (if (%null? m) (regexp-no-match r bits)
              (begin (if (rx-has bits (%or RXF-G RXF-Y)) (js-put r (quote lastIndex) (%car (%cdr m)) #t) 0)
                     (rx-match-array s m prog)))))))

; ---- RegExp.prototype: exec, test, toString and the getters ----
(define (rx-getter name f on-proto)                                ; f of the flags block; on RegExp.prototype itself on-proto
  (native name 0 (fn (this args nt)
    (cond ((cls? this (quote regexp)) (f (%load this 3)))
          ((%eq? this RXP) on-proto)
          (else (throw-type (quote not-a-regexp)))))))
(define (rx-flag-getter name bit)
  (rx-getter name (fn (d) (bool (rx-has (%load d RXD-BITS) bit))) (quote ())))
(define (rx-source-text src)                                       ; EscapeRegExpPattern: / and line breaks escaped
  (if (%lt (%symbyte src 0) 0) "(?:)" (%symbytes (rev (rx-src-codes src 0 0 (quote ()))))))
(define (rx-src-codes s i prev acc)
  (let ((c (%symbyte s i)))
    (cond ((%lt c 0) acc)
          ((if (%eq c 47) (%eq prev 92) 0) (rx-src-codes s (%add i 1) c (%cons c acc)))
          ((%eq c 47) (rx-src-codes s (%add i 1) c (%cons 47 (%cons 92 acc))))
          ((%eq c 10) (rx-src-codes s (%add i 1) c (%cons 110 (%cons 92 acc))))
          ((%eq c 13) (rx-src-codes s (%add i 1) c (%cons 114 (%cons 92 acc))))
          (else (rx-src-codes s (%add i 1) c (%cons c acc))))))
(define (rx-exec-value r s)                                        ; RegExpExec: a user exec when it is callable
  (let ((e (js-get r (quote exec))))
    (if (callable? e) (js-call e r (list1 s)) (regexp-builtin-exec r s))))
(define (install-regexp-proto)
  (begin
    (defn RXP (quote exec) 1 (fn (this args nt) (regexp-builtin-exec (rx-this this) (to-string (arg args 0)))))
    (defn RXP (quote test) 1 (fn (this args nt) (bool (not (nullish? (rx-exec-value (rx-this this) (to-string (arg args 0))))))))
    (defn RXP (quote toString) 0 (fn (this args nt)
      (%symcat (%symcat (%symcat "/" (to-string (js-get this (quote source)))) "/") (to-string (js-get this (quote flags))))))
    (def-accessor RXP (quote source)
      (rx-getter (quote source) (fn (d) (rx-source-text (%load d RXD-SRC))) "(?:)") (quote ()) 4)
    (def-accessor RXP (quote flags)
      (rx-getter (quote flags) (fn (d) (rx-canon (%load d RXD-BITS))) EMPTY) (quote ()) 4)
    (install-regexp-flags)))
(define (install-regexp-flags)
  (begin
    (def-accessor RXP (quote global) (rx-flag-getter (quote global) RXF-G) (quote ()) 4)
    (def-accessor RXP (quote ignoreCase) (rx-flag-getter (quote ignoreCase) RXF-I) (quote ()) 4)
    (def-accessor RXP (quote multiline) (rx-flag-getter (quote multiline) RXF-M) (quote ()) 4)
    (def-accessor RXP (quote dotAll) (rx-flag-getter (quote dotAll) RXF-S) (quote ()) 4)
    (def-accessor RXP (quote unicode) (rx-flag-getter (quote unicode) RXF-U) (quote ()) 4)
    (def-accessor RXP (quote unicodeSets) (rx-flag-getter (quote unicodeSets) RXF-V) (quote ()) 4)
    (def-accessor RXP (quote sticky) (rx-flag-getter (quote sticky) RXF-Y) (quote ()) 4)
    (def-accessor RXP (quote hasIndices) (rx-flag-getter (quote hasIndices) RXF-D) (quote ()) 4)))
(define (install-regexp g)
  (let ((R (ctor g (quote RegExp) 2 RXP (fn (this args nt) (regexp-ctor this args nt)))))
    (begin (install-regexp-proto) R)))
