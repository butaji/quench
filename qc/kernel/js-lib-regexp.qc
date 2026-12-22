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
(define RX-FLAG-ROWS (quote ((hasIndices 100) (global 103) (ignoreCase 105) (multiline 109) (dotAll 115)
                             (unicode 117) (unicodeSets 118) (sticky 121))))   ; the flag properties, letters in order
(define (rx-flags-go o rows acc)                                   ; the letters of the true flag properties, reversed
  (if (%null? rows) acc
      (let ((r (%car rows)))
        (rx-flags-go o (%cdr rows) (if (truthy? (js-get o (%car r))) (%cons (%car (%cdr r)) acc) acc)))))
(define (rx-flags-text o) (%symbytes (rev (rx-flags-go o RX-FLAG-ROWS (quote ())))))   ; the flags getter, read generically

; ToLength for lastIndex and length: to-length compares a float with %le (a crash for Infinity and 1e300), so the
; float cases are settled here: a non-integral or infinite number is below 0 or above 2^53-1, NaN is 0
(define (rx-length v)
  (let ((n (to-integer v)))
    (if (int? n) (if (%le n 0) 0 (if (%lt 9007199254740991 n) 9007199254740991 n)) (if (%flt n 0.0) 0 9007199254740991))))
; ---- creating: the pattern is parsed once for each RegExp object made ----
(define (rx-text-bytes s i) (let ((c (%symbyte s i))) (if (%lt c 0) (quote ()) (%cons c (rx-text-bytes s (%add i 1))))))
(define (regexp-compile src fl)                                    ; (NODE . NCAPS), or a SyntaxError
  (let ((r (js-regex-parse (rx-text-bytes src 0) (rx-text-bytes fl 0))))
    (if (%eq? (%car r) (quote error)) (throw-syntax (%cdr r)) (uni-bind r))))
(define (regexp-make proto src fl)
  (let* ((d (%alloc 4)) (o (mkobj proto (quote regexp) d)))
    (begin (%store d RXD-PROG (regexp-compile src fl)) (%store d RXD-SRC src) (%store d RXD-FLAGS fl)
           (%store d RXD-BITS (rx-bits-of (rx-text-bytes fl 0) 0))
           (def-data o (quote lastIndex) 0 1)
           o)))
(define (REGEXP-NEW p f)                                           ; RegExpCreate: a literal's source and flags, or any values (undefined is "")
  (regexp-make RXP (if (%null? p) EMPTY (to-string p)) (if (%null? f) EMPTY (to-string f))))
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
      (begin (rx-def-name o (%car (%car names)) (%load b (%sub (%cdr (%car names)) 1))) (rx-def-names o b (%cdr names)))))
(define (rx-def-name o k v)                                        ; a duplicate name keeps the group that matched
  (if (if (%null? v) (if (%null? (gopd o k)) 0 1) 0) 0 (def-data o k v 7)))
; the match array of a match (START END CAPS) of prog on s
(define (rx-u asc s b) (if asc b (byte->u16 s b)))                 ; a byte index as a UTF-16 unit index
(define (rx-caps-units asc s caps)
  (if (%null? caps) caps
      (%cons (let ((v (%car caps))) (if (%null? v) v (%cons (rx-u asc s (%car v)) (rx-u asc s (%cdr v)))))
             (rx-caps-units asc s (%cdr caps)))))
(define (rx-units s m)                                             ; a byte match (START END CAPS) in UTF-16 units
  (let ((asc (str-ascii? s)))
    (list (rx-u asc s (%car m)) (rx-u asc s (%car (%cdr m))) (rx-caps-units asc s (%car (%cdr (%cdr m)))))))
; the match array of a match: m in bytes (the texts), um in UTF-16 units (index, indices)
(define (rx-match-array s m um prog)
  (let* ((n (%cdr prog)) (b (rx-texts (%alloc (if (%eq n 0) 1 n)) s (%car (%cdr (%cdr m))) 1 n))
         (a (mkarray (%cons (tsub s (%car m) (%car (%cdr m))) (rx-block-list b 0 n)))))
    (begin (def-data a (quote index) (%car um) 7) (def-data a (quote input) s 7)
           (def-data a (quote groups) (rx-groups b (rx-names prog)) 7)
           a)))
(define (rx-span v) (if (%null? v) (quote ()) (mkarray (%cons (%car v) (%cons (%cdr v) (quote ()))))))
(define (rx-spans b caps i)                                        ; block word i-1 = the [start, end) array of group i
  (if (%null? caps) b (begin (%store b (%sub i 1) (rx-span (%car caps))) (rx-spans b (%cdr caps) (%add i 1)))))
(define (rx-indices-array um prog)                                 ; the d flag's indices: spans of the match and its groups
  (let* ((n (%cdr prog)) (b (rx-spans (%alloc (if (%eq n 0) 1 n)) (%car (%cdr (%cdr um))) 1))
         (a (mkarray (%cons (rx-span (%cons (%car um) (%car (%cdr um)))) (rx-block-list b 0 n)))))
    (begin (def-data a (quote groups) (rx-groups b (rx-names prog)) 7) a)))
(define (regexp-no-match r bits)                                   ; a failure: lastIndex 0 when global or sticky
  (begin (if (rx-has bits (%or RXF-G RXF-Y)) (js-put r (quote lastIndex) 0 #t) 0) NULL))
(define (regexp-builtin-exec r s)
  (let* ((d (%load r 3)) (bits (%load d RXD-BITS)) (prog (%load d RXD-PROG))
         (li (rx-length (js-get r (quote lastIndex))))
         (start (if (rx-has bits (%or RXF-G RXF-Y)) li 0)))
    (if (%lt (u16-len s) start) (regexp-no-match r bits)
        (let ((m (re-exec prog s (u16->byte s start) (rx-has bits RXF-Y))))
          (if (%null? m) (regexp-no-match r bits)
              (let ((um (rx-units s m)))
                (begin (if (rx-has bits (%or RXF-G RXF-Y)) (js-put r (quote lastIndex) (%car (%cdr um)) #t) 0)
                       (rx-with-indices (rx-match-array s m um prog) bits um prog))))))))
(define (rx-with-indices a bits um prog)
  (begin (if (rx-has bits RXF-D) (def-data a (quote indices) (rx-indices-array um prog) 7) 0) a))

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
(define (install-regexp-accessors)                                 ; source, flags and the flag getters: accessors, not rows
  (begin
    (def-accessor RXP (quote source)
      (rx-getter (quote source) (fn (d) (rx-source-text (%load d RXD-SRC))) "(?:)") (quote ()) 4)
    (def-accessor RXP (quote flags)
      (native "get flags" 0 (fn (this args nt) (rx-flags-text (rx-obj this)))) (quote ()) 4)
    (def-accessor RXP (quote global) (rx-flag-getter (quote global) RXF-G) (quote ()) 4)
    (def-accessor RXP (quote ignoreCase) (rx-flag-getter (quote ignoreCase) RXF-I) (quote ()) 4)
    (def-accessor RXP (quote multiline) (rx-flag-getter (quote multiline) RXF-M) (quote ()) 4)
    (def-accessor RXP (quote dotAll) (rx-flag-getter (quote dotAll) RXF-S) (quote ()) 4)
    (def-accessor RXP (quote unicode) (rx-flag-getter (quote unicode) RXF-U) (quote ()) 4)
    (def-accessor RXP (quote unicodeSets) (rx-flag-getter (quote unicodeSets) RXF-V) (quote ()) 4)
    (def-accessor RXP (quote sticky) (rx-flag-getter (quote sticky) RXF-Y) (quote ()) 4)
    (def-accessor RXP (quote hasIndices) (rx-flag-getter (quote hasIndices) RXF-D) (quote ()) 4)))
(define (rx-proto-rows)                                            ; RegExp.prototype's methods, as (bi ...) rows
  (list (bi "exec" 1 (quote any) (quote (any)) (fn (this s) (regexp-builtin-exec (rx-this this) (to-string s))))
        (bi "test" 1 (quote any) (quote (any)) (fn (this s) (bool (not (nullish? (rx-exec-value (rx-this this) (to-string s)))))))
        (bi "toString" 0 (quote any) (quote ()) (fn (this)
          (%symcat (%symcat (%symcat "/" (to-string (js-get this (quote source)))) "/") (to-string (js-get this (quote flags))))))))
; ---- RegExp.escape: EncodeForRegExpEscape over the code points of the string (bytes decoded as UTF-8) ----
(define RXE-HEX "0123456789abcdef")
(define RXE-BACKSLASH 92) (define RXE-X 120) (define RXE-U 117)
(define RXE-BYTE-LIMIT 256)
(define RXE-LEAD-1 128) (define RXE-LEAD-2 224) (define RXE-LEAD-3 240)
(define RXE-CONT-BITS 6) (define RXE-CONT-MASK 63)
(define (rxe-lead-len b)
  (cond ((%lt b RXE-LEAD-1) 1) ((%lt b RXE-LEAD-2) 2) ((%lt b RXE-LEAD-3) 3) (else 4)))
(define (rxe-lead-bits b n)                                        ; the bits of a lead byte of an n-byte sequence
  (cond ((%eq n 1) b) ((%eq n 2) (%and b 31)) ((%eq n 3) (%and b 15)) (else (%and b 7))))
(define (rxe-cont s i k cp)                                        ; the k continuation bytes from i on, folded into cp
  (if (%le k 0) cp (rxe-cont s (%add i 1) (%sub k 1) (%or (%shl cp RXE-CONT-BITS) (%and (%symbyte s i) RXE-CONT-MASK)))))
(define (rxe-decode s i)                                           ; (CODE-POINT . NEXT-INDEX) of the character at i
  (let* ((b (%symbyte s i)) (n (rxe-lead-len b)))
    (%cons (rxe-cont s (%add i 1) (%sub n 1) (rxe-lead-bits b n)) (%add i n))))
(define (rxe-hex-go cp k acc)                                      ; the hex digits of cp from bit k down, pushed onto acc
  (if (%lt k 0) acc (rxe-hex-go cp (%sub k 4) (%cons (%symbyte RXE-HEX (%and (%shr cp k) 15)) acc))))
(define (rxe-hex-text letter c n)                                  ; \letter and the n lowercase hex digits of c
  (tbuild (rxe-hex-go c (%mul 4 (%sub n 1)) (%cons letter (%cons RXE-BACKSLASH (quote ()))))))
(define (rxe-pair a b) (tfrom (%cons a (%cons b (quote ())))))
(define (rxe-ctl-letter c)                                         ; the letter of a ControlEscape, or 0
  (case c ((9) 116) ((10) 110) ((11) 118) ((12) 102) ((13) 114) (else 0)))
(define (rxe-syntax? c)                                            ; ^$\.*+?()[]{}|/
  (case c ((94 36 92 46 42 43 63 40 41 91 93 123 125 124 47) 1) (else 0)))
(define (rxe-punct? c)                                             ; the other punctuators, written as \xNN
  (case c ((44 45 61 60 62 35 38 33 37 58 59 64 126 39 96 34) 1) (else 0)))
(define (rxe-space? c)                                             ; WhiteSpace and LineTerminator beyond the controls
  (cond ((%eq c 32) 1) ((%eq c 160) 1) ((%eq c 5760) 1) ((re-in? c 8192 8202) 1) ((re-in? c 8232 8233) 1)
        ((%eq c 8239) 1) ((%eq c 8287) 1) ((%eq c 12288) 1) ((%eq c 65279) 1) (else 0)))
(define (rxe-alnum? c) (if (re-in? c 48 57) 1 (if (re-in? c 65 90) 1 (re-in? c 97 122))))
(define (rxe-escape c first)                                       ; the escape text of code point c, or () for c itself
  (cond ((if first (rxe-alnum? c) 0) (rxe-hex-text RXE-X c 2))
        ((%lt 0 (rxe-ctl-letter c)) (rxe-pair RXE-BACKSLASH (rxe-ctl-letter c)))
        ((%eq (rxe-syntax? c) 1) (rxe-pair RXE-BACKSLASH c))
        ((%eq (rxe-punct? c) 1) (rxe-hex-text RXE-X c 2))
        ((%eq (rxe-space? c) 1) (if (%lt c RXE-BYTE-LIMIT) (rxe-hex-text RXE-X c 2) (rxe-hex-text RXE-U c 4)))
        (else (quote ()))))
(define (rxe-run s i acc)                                          ; the escaped bytes of s from i, reversed onto acc
  (if (%lt (%symbyte s i) 0) acc
      (let* ((d (rxe-decode s i)) (esc (rxe-escape (%car d) (%eq i 0))))
        (rxe-run s (%cdr d) (if (%null? esc) (tpush-range s i (%cdr d) acc) (tpush esc acc))))))
(define (regexp-escape-text s)                                     ; RegExp.escape of the value s, which must be a string
  (if (str? s) (tbuild (rxe-run s 0 (quote ()))) (throw-type (quote not-a-string))))

(define (install-regexp g)                                         ; the one entry point: every RegExp global and method
  (let ((R (ctor g (quote RegExp) 2 RXP (fn (this args nt) (regexp-ctor this args nt)))))
    (begin (set! RX-CTOR R) (install-regexp-accessors) (def-builtins RXP (rx-proto-rows)) (def-symbol-rows RXP (rx-symbol-rows))
           (def-data RXSI SYM-TOSTRINGTAG "RegExp String Iterator" 4) (def-builtins RXSI (rx-iter-rows))
           (install-regexp-symbols g) (def-builtins R (rx-ctor-rows))
           R)))

; ---- the well-known symbols of RegExp, and RegExp.prototype[@@match], [@@matchAll], [@@replace], [@@search], [@@split] ----
(define SYM-MATCH (mksym (quote Symbol.match)))
(define SYM-MATCHALL (mksym (quote Symbol.matchAll)))
(define SYM-REPLACE (mksym (quote Symbol.replace)))
(define SYM-SEARCH (mksym (quote Symbol.search)))
(define SYM-SPLIT (mksym (quote Symbol.split)))
(define RXSI (mkobj ITERP (quote object) (quote ())))              ; %RegExpStringIteratorPrototype%
(define (rx-obj v) (if (obj? v) v (throw-type (quote not-an-object))))
(define (rx-text-has? s c i)                                       ; does the flags text s contain byte c from i on
  (let ((b (%symbyte s i))) (if (%lt b 0) 0 (if (%eq b c) 1 (rx-text-has? s c (%add i 1))))))
(define (rx-global? rx) (rx-text-has? (to-string (js-get rx (quote flags))) 103 0))
(define (rx-advance-last rx)                                       ; lastIndex past the empty match (AdvanceStringIndex)
  (let ((li (rx-length (js-get rx (quote lastIndex))))) (js-put rx (quote lastIndex) (%add li 1) #t)))
(define (rx-match-text r) (to-string (js-get r 0)))
(define (rx-matched-all rx s acc)                                  ; the matched strings of the global matches, reversed
  (let ((r (rx-exec-value rx s)))
    (if (nullish? r) acc
        (begin (if (%eq? (rx-match-text r) EMPTY) (rx-advance-last rx) 0)
               (rx-matched-all rx s (%cons (rx-match-text r) acc))))))
(define (rx-match rx s)
  (if (rx-global? rx)
      (begin (js-put rx (quote lastIndex) 0 #t)
             (let ((acc (rx-matched-all rx s (quote ())))) (if (%null? acc) NULL (mkarray (rev acc)))))
      (rx-exec-value rx s)))
(define (rx-iter-state this) (if (cls? this (quote rxiter)) (%load this 3) (throw-type (quote not-a-regexp-iterator))))
(define (rx-iter-next this)
  (let ((st (rx-iter-state this)))
    (if (%eq (%load st 3) 1) (iter-result () #t)
        (let ((m (rx-exec-value (%load st 0) (%load st 1))))
          (cond ((nullish? m) (begin (%store st 3 1) (iter-result () #t)))
                ((%eq (%load st 2) 0) (begin (%store st 3 1) (iter-result m #f)))
                (else (begin (if (%eq? (rx-match-text m) EMPTY) (rx-advance-last (%load st 0)) 0)
                             (iter-result m #f))))))))
(define (rx-match-iter rx s)                                       ; a fresh RegExp over the same source, from lastIndex
  (let* ((fl (to-string (js-get rx (quote flags))))
         (matcher (regexp-make RXP (to-string (js-get rx (quote source))) fl))
         (st (%alloc 4)))
    (begin (js-put matcher (quote lastIndex) (rx-length (js-get rx (quote lastIndex))) #t)
           (%store st 0 matcher) (%store st 1 s)
           (%store st 2 (if (rx-text-has? fl 103 0) 1 0)) (%store st 3 0)
           (mkobj RXSI (quote rxiter) st))))
(define (rx-search rx s)
  (let ((prev (js-get rx (quote lastIndex))))
    (begin (if (same-value prev 0) 0 (js-put rx (quote lastIndex) 0 #t))
           (let* ((m (rx-exec-value rx s)) (cur (js-get rx (quote lastIndex))))
             (begin (if (same-value cur prev) 0 (js-put rx (quote lastIndex) prev #t))
                    (if (nullish? m) -1 (js-get m (quote index))))))))

; GetSubstitution: the replacement text of template tpl, over a match: the context block holds the matched text,
; the subject, the position, the capture texts (a block, word i-1 = group i), their count and the named groups
(define SUB-MATCHED 0) (define SUB-STR 1) (define SUB-POS 2) (define SUB-CAPS 3) (define SUB-N 4) (define SUB-NAMED 5)
(define (rx-subst-text tpl ctx)
  (%symbytes (rev (rx-subst-go tpl 0 (tlen tpl) ctx (quote ())))))
(define (rx-cap-bytes ctx k acc)                                   ; the text of group k (1-based), or nothing
  (let ((v (%load (%load ctx SUB-CAPS) (%sub k 1)))) (if (%null? v) acc (re-push-rest acc v 0))))
(define (rx-subst-go tpl i n ctx acc)
  (if (%le n i) acc
      (let ((c (%symbyte tpl i)) (d (%symbyte tpl (%add i 1))))
        (if (%eq c 36) (rx-subst-dollar tpl i n d ctx acc)
            (rx-subst-go tpl (%add i 1) n ctx (%cons c acc))))))
(define (rx-subst-dollar tpl i n d ctx acc)                        ; the $ at i, followed by byte d
  (cond ((%eq d 36) (rx-subst-go tpl (%add i 2) n ctx (%cons 36 acc)))
        ((%eq d 38) (rx-subst-go tpl (%add i 2) n ctx (re-push-rest acc (%load ctx SUB-MATCHED) 0)))
        ((%eq d 96) (rx-subst-go tpl (%add i 2) n ctx (re-push acc (%load ctx SUB-STR) 0 (%load ctx SUB-POS))))
        ((%eq d 39) (rx-subst-go tpl (%add i 2) n ctx (rx-push-after ctx acc)))
        ((%eq d 60) (rx-subst-named tpl i n ctx acc))
        ((re-in? d 48 57) (rx-subst-number tpl i n d ctx acc))
        (else (rx-subst-go tpl (%add i 1) n ctx (%cons 36 acc)))))
(define (rx-push-after ctx acc)                                    ; the subject from the match's end on
  (let ((e (%add (%load ctx SUB-POS) (tlen (%load ctx SUB-MATCHED)))))
    (re-push-rest acc (%load ctx SUB-STR) e)))
(define (rx-subst-number tpl i n d ctx acc)
  (let* ((m (%load ctx SUB-N)) (d2 (%symbyte tpl (%add i 2))) (two (%add (%mul (%sub d 48) 10) (%sub d2 48))))
    (cond ((if (re-in? d2 48 57) (if (%lt 0 two) (%le two m) 0) 0)
           (rx-subst-go tpl (%add i 3) n ctx (rx-cap-bytes ctx two acc)))
          ((if (%lt 0 (%sub d 48)) (%le (%sub d 48) m) 0)
           (rx-subst-go tpl (%add i 2) n ctx (rx-cap-bytes ctx (%sub d 48) acc)))
          (else (rx-subst-go tpl (%add i 1) n ctx (%cons 36 acc))))))
(define (rx-subst-named tpl i n ctx acc)
  (let* ((named (%load ctx SUB-NAMED)) (j (rx-find-close tpl (%add i 2) n)))
    (if (if (%null? named) 1 (%lt j 0)) (rx-subst-go tpl (%add i 1) n ctx (%cons 36 acc))
        (let ((v (js-get named (tsub tpl (%add i 2) j))))
          (rx-subst-go tpl (%add j 1) n ctx (if (%null? v) acc (re-push-rest acc (to-string v) 0)))))))
(define (rx-find-close tpl i n)                                    ; the > from i on, or -1
  (cond ((%le n i) -1) ((%eq (%symbyte tpl i) 62) i) (else (rx-find-close tpl (%add i 1) n))))
(define (rx-replace rx s rv)                                       ; RegExp.prototype[@@replace]: rv a function or a template
  (begin (if (rx-global? rx) (js-put rx (quote lastIndex) 0 #t) 0)
         (rx-replaced (rx-results rx s (rx-global? rx) (quote ())) s rv)))
(define (rx-results rx s global acc)                               ; the match results in order (one unless global)
  (let ((r (rx-exec-value rx s)))
    (cond ((nullish? r) (rev acc))
          ((not global) (rev (%cons r acc)))
          (else (begin (if (%eq? (rx-match-text r) EMPTY) (rx-advance-last rx) 0)
                       (rx-results rx s #t (%cons r acc)))))))
(define (rx-replaced results s rv)
  (let ((pieces (rx-pieces results s rv 0 (quote ()))))
    (tjoin (rev pieces) EMPTY)))
(define (rx-pieces results s rv next acc)                          ; the pieces of the subject and replacements, reversed
  (if (%null? results) (%cons (tsub s next (tlen s)) acc)
      (let* ((r (%car results)) (matched (rx-match-text r)) (pu (tclip (to-integer (js-get r (quote index))) 0 (u16-len s)))
             (pos (u16->byte s pu))
             (rep (rx-replacement r matched s pu pos rv))
             (acc2 (if (%le next pos) (%cons rep (%cons (tsub s next pos) acc)) acc))
             (next2 (if (%le next pos) (%add pos (tlen matched)) next)))
        (rx-pieces (%cdr results) s rv next2 acc2))))
(define (rx-replacement r matched s pu pos rv)                     ; pu: the match index in units (for a function); pos: its byte index
  (let* ((ncap (rx-ncap r)) (caps (rx-caps-block r ncap)) (named (js-get r (quote groups))))
    (if (callable? rv)
        (to-string (js-call rv () (app (%cons matched (rx-block-list caps 0 ncap))
                                      (%cons pu (%cons s (if (%null? named) (quote ()) (list1 named)))))))
        (rx-subst-text rv (rx-ctx matched s pos caps ncap named)))))
(define (rx-ncap r) (let ((n (rx-length (js-get r (quote length))))) (if (%lt 0 n) (%sub n 1) 0)))
(define (rx-caps-block r ncap)                                     ; the capture texts of r as a block
  (let ((b (%alloc (if (%eq ncap 0) 1 ncap))))
    (rx-fill-caps b r 0 ncap)))
(define (rx-fill-caps b r i n)
  (if (%lt i n) (begin (%store b i (rx-cap-str (js-get r (%add i 1)))) (rx-fill-caps b r (%add i 1) n)) b))
(define (rx-cap-str v) (if (nullish? v) (quote ()) (to-string v)))
(define (rx-ctx matched s pos caps ncap named)
  (let ((c (%alloc 6)))
    (begin (%store c SUB-MATCHED matched) (%store c SUB-STR s) (%store c SUB-POS pos) (%store c SUB-CAPS caps)
           (%store c SUB-N ncap) (%store c SUB-NAMED (if (%null? named) (quote ()) named)) c)))
(define RX-CTOR NULL)                                              ; %RegExp%, set by install-regexp
(define (rx-species rx dflt)                                       ; SpeciesConstructor(rx, dflt)
  (let ((c (js-get rx (quote constructor))))
    (cond ((nullish? c) dflt)
          ((not (obj? c)) (throw-type (quote species-constructor-not-object)))
          (else (let ((s (js-get c SYM-SPECIES)))
                  (cond ((nullish? s) dflt)
                        ((constructor? s) s)
                        (else (throw-type (quote species-not-a-constructor)))))))))
(define (rx-split rx s limit)                                      ; RegExp.prototype[@@split]: a sticky copy (made by the species constructor) walks the subject
  (let* ((fl (to-string (js-get rx (quote flags))))
         (sticky (if (rx-text-has? fl 121 0) fl (%symcat fl "y")))
         (C (rx-species rx RX-CTOR))
         (sp (js-construct C (list rx sticky) C))
         (lim (if (nullish? limit) RX-SPLIT-ALL (to-uint32 limit)))
         (size (u16-len s)))
    (cond ((%eq lim 0) (mkarray (quote ())))
          ((%eq size 0) (if (nullish? (rx-exec-value sp s)) (mkarray (list1 s)) (mkarray (quote ()))))
          (else (rx-split-go sp s size lim 0 0 (quote ()) 0)))))
(define RX-SPLIT-ALL 4294967295)
(define (rx-split-end acc) (mkarray (rev acc)))
(define (rx-split-go sp s size lim p q acc n)                      ; q walks the subject; p is the last piece's end
  (if (%le size q) (rx-split-end (%cons (u16-slice s p size) acc))
      (begin
        (js-put sp (quote lastIndex) q #t)
        (let ((z (rx-exec-value sp s)))
          (if (nullish? z) (rx-split-go sp s size lim p (%add q 1) acc n)
              (let ((e (tclip (rx-length (js-get sp (quote lastIndex))) 0 size)))
                (if (%eq e p) (rx-split-go sp s size lim p (%add q 1) acc n)
                    (let ((r (rx-split-items (%cons (u16-slice s p q) (rx-caps-of z 1 (rx-ncap z))) acc n lim)))
                      (if (%eq (%cdr r) lim) (rx-split-end (%car r))
                          (rx-split-go sp s size lim e e (%car r) (%cdr r))))))))))) 
(define (rx-caps-of z i n) (if (%lt n i) (quote ()) (%cons (js-get z i) (rx-caps-of z (%add i 1) n))))
(define (rx-split-items items acc n lim)                           ; pushes items while below lim: (ACC . N)
  (if (if (%null? items) 1 (%eq n lim)) (%cons acc n) (rx-split-items (%cdr items) (%cons (%car items) acc) (%add n 1) lim)))

(define (install-regexp-symbols g)
  (let ((Sy (js-get g (quote Symbol))))
    (begin (def-data Sy (quote match) SYM-MATCH 0) (def-data Sy (quote matchAll) SYM-MATCHALL 0)
           (def-data Sy (quote replace) SYM-REPLACE 0) (def-data Sy (quote search) SYM-SEARCH 0)
           (def-data Sy (quote split) SYM-SPLIT 0))))
(define (rx-symbol-rows)                                          ; (KEY . ROW): a symbol key, and the row whose name is its "[Symbol.x]"
  (list (%cons SYM-MATCH (bi "[Symbol.match]" 1 (quote any) (quote (any)) (fn (this s) (rx-match (rx-obj this) (to-string s)))))
        (%cons SYM-MATCHALL (bi "[Symbol.matchAll]" 1 (quote any) (quote (any)) (fn (this s) (rx-match-iter (rx-obj this) (to-string s)))))
        (%cons SYM-REPLACE (bi "[Symbol.replace]" 2 (quote any) (quote (any any))
          (fn (this s rv) (rx-replace (rx-obj this) (to-string s) (rx-replace-value rv)))))
        (%cons SYM-SEARCH (bi "[Symbol.search]" 1 (quote any) (quote (any)) (fn (this s) (rx-search (rx-obj this) (to-string s)))))
        (%cons SYM-SPLIT (bi "[Symbol.split]" 2 (quote any) (quote (any any)) (fn (this s lim) (rx-split (rx-obj this) (to-string s) lim))))))
(define (def-symbol-rows o rows)                                   ; def-builtins for symbol keys: the function is named by its row
  (if (%null? rows) o
      (let* ((r (%car rows)) (b (%cdr r)) (tw (%car (%cdr (%cdr b)))) (ws (%car (%cdr (%cdr (%cdr b)))))
             (algo (%car (%cdr (%cdr (%cdr (%cdr b))))))
             (f (native (%car b) (%car (%cdr b)) (bi-run tw ws algo))))
        (begin (def-method o (%car r) f) (def-symbol-rows o (%cdr rows))))))
(define (rx-iter-rows) (list (bi "next" 0 (quote any) (quote ()) (fn (this) (rx-iter-next this)))))
(define (rx-ctor-rows) (list (bi "escape" 1 (quote any) (quote (any)) (fn (this s) (regexp-escape-text s)))))
(define (rx-replace-value v) (if (callable? v) v (to-string v)))
