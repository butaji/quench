; js-lib-string.qc: String, String.fromCharCode/fromCodePoint/raw and String.prototype on js.qc's object model,
; over the shared text core (lib/text.qc). A string is a symbol of UTF-8 bytes, so indexes and lengths are bytes
; for now: every index computation goes through sp-len, sp-unit and sp-cut, the one place to switch to UTF-16.
; Each method is a named function (this args nt); the tables at the end are the builtins as data.

(define SP-UINT32-MAX 4294967295)                  ; the default split limit (2^32 - 1)
(define SP-CP-MAX 1114111)                         ; U+10FFFF, the last code point

; ---- index space: the only place that knows the text model ----
(define (sp-len s) (tlen s))                       ; length in units
(define (sp-unit s i) (tcode s i))                 ; unit i, -1 past the end
(define (sp-cut s a b) (tsub s a b))               ; units [a, b), clamped; b <= a gives ""
(define (sp-ch t) (tcode t 0))                     ; the unit of the one-character text t
(define (sp-length v)                              ; ToLength, safe for -Infinity (js.qc's to-length compares it as an int)
  (let ((n (sp-int v)))
    (cond ((int? n) (if (< n 0) 0 (if (< 9007199254740991 n) 9007199254740991 n))) ((%flt n 0.0) 0) (else 9007199254740991))))

; ---- positions: ToIntegerOrInfinity results into indexes ----
(define (sp-int v) (let ((n (to-integer v))) (if (if (int? n) #f (%feq n 0.0)) 0 n)))   ; -0 is 0; inf stays a float
(define (sp-clip n len) (cond ((int? n) (tclip n 0 len)) ((%flt n 0.0) 0) (else len)))   ; n in [0, len]
(define (sp-pos v len) (sp-clip (sp-int v) len))                                     ; argument position
(define (sp-rel v len)                             ; slice-style: a negative position counts back from len
  (let ((n (sp-int v))) (if (int? n) (sp-clip (if (< n 0) (+ len n) n) len) (sp-clip n len))))
(define (sp-known n len) (if (int? n) (if (<= 0 n) (if (< n len) n -1) -1) -1))   ; the index n, or -1 past s
(define (sp-last-pos v len)                        ; lastIndexOf: NaN (or no argument) means the end
  (let ((x (to-number v))) (if (nan? x) len (sp-clip (sp-int x) len))))

; ---- conversions and protocol steps ----
(define (sp-str v) (to-string (coercible v)))      ; RequireObjectCoercible, then ToString (a method's this)
; IsRegExp: an object whose @@match is truthy, or else one with a RegExp slot
(define (sp-regexp? v)
  (bool (if (obj? v) (let ((m (js-get v SYM-MATCH))) (if (nullish? m) (cls? v (quote regexp)) (truthy? m))) #f)))
; GetMethod(v, sym) for an object v: the method, or () when v has none; a non-callable one throws.
; A primitive (undefined, null, a string or a number) has no protocol lookup: its string path runs.
(define (sp-method v sym)
  (if (not (obj? v)) (quote ())
      (let ((m (js-get v sym)))
        (cond ((nullish? m) (quote ())) ((callable? m) m) (else (throw-type (quote symbol-method-not-callable)))))))
; the search text of includes, startsWith, endsWith: a RegExp is a TypeError, else ToString
(define (sp-search-text v) (if (sp-regexp? v) (throw-type (quote first-argument-is-regexp)) (to-string v)))
; re[sym](S), or RegExpCreate(re, flags)[sym](S) when re has no such method (match, matchAll, search)
(define (sp-by-protocol o re sym flags)
  (let ((m (sp-method re sym)))
    (if (%null? m)
        (let* ((s (to-string o)) (rx (REGEXP-NEW re flags))) (js-call (js-get rx sym) rx (list s)))
        (js-call m re (list o)))))
; matchAll and replaceAll: a RegExp argument must carry the g flag
(define (sp-require-global re)
  (let ((f (to-string (coercible (js-get re (quote flags))))))
    (if (< (tfind f (quote g) 0) 0) (throw-type (quote regexp-needs-g-flag)) 0)))
(define (sp-check-global re) (if (nullish? re) 0 (if (sp-regexp? re) (sp-require-global re) 0)))

; ---- replacement and splitting over plain text ----
(define (sp-escape d matched s pos)                ; what "$" followed by unit d stands for, () if not an escape
  (cond ((= d (sp-ch "$")) "$") ((= d (sp-ch "&")) matched)
        ((= d (sp-ch "`")) (sp-cut s 0 pos))
        ((= d (sp-ch "'")) (sp-cut s (+ pos (sp-len matched)) (sp-len s)))
        (else (quote ()))))
(define (sp-expand-go tpl matched s pos k acc)     ; GetSubstitution with no captures, from unit k on
  (let* ((c (sp-unit tpl k))
         (e (if (= c (sp-ch "$")) (sp-escape (sp-unit tpl (+ k 1)) matched s pos) (quote ()))))
    (cond ((< c 0) acc)
          ((%null? e) (sp-expand-go tpl matched s pos (+ k 1) (%cons c acc)))
          (else (sp-expand-go tpl matched s pos (+ k 2) (tpush e acc))))))
(define (sp-expand tpl matched s pos) (tbuild (sp-expand-go tpl matched s pos 0 (quote ()))))
; the unit positions of pat in s from k on: every one (all?) or only the first
(define (sp-positions s pat k all?)
  (let ((p (tfind s pat k)))
    (cond ((< p 0) (quote ()))
          ((not all?) (list p))
          (else (%cons p (sp-positions s pat (+ p (if (< 0 (tlen pat)) (tlen pat) 1)) all?))))))
(define (sp-replacement s pat rep p)               ; a function is called with (match, position, s); a template expands
  (if (callable? rep) (to-string (js-call rep (quote ()) (list pat p s))) (sp-expand rep pat s p)))
(define (sp-splice-go s pat rep ps k acc)          ; s with each match at ps replaced; k is where the next piece starts
  (if (%null? ps) (tpush-range s k (sp-len s) acc)
      (let ((p (%car ps)))
        (sp-splice-go s pat rep (%cdr ps) (+ p (sp-len pat))
                      (tpush (sp-replacement s pat rep p) (tpush-range s k p acc))))))
(define (sp-splice s pat rep ps) (tbuild (sp-splice-go s pat rep ps 0 (quote ()))))
(define (sp-take xs n) (if (if (%null? xs) #t (< n 1)) (quote ()) (%cons (%car xs) (sp-take (%cdr xs) (- n 1)))))
(define (sp-split-by s sep r lim)                  ; split(sep, lim) on plain text; r is ToString(sep)
  (cond ((= lim 0) (mkarray (quote ())))
        ((%null? sep) (mkarray (list s)))
        (else (mkarray (sp-take (tsplit s r) lim)))))

; ---- code points: UTF-8 of a code unit list, and of a code point ----
(define (sp-high? u) (if (<= 55296 u) (<= u 56319) 0))   ; U+D800..U+DBFF
(define (sp-low? u) (if (<= 56320 u) (<= u 57343) 0))    ; U+DC00..U+DFFF
(define (sp-pair-here? us)                         ; a high unit followed by a low one
  (if (%null? (%cdr us)) #f (if (sp-high? (%car us)) (sp-low? (%car (%cdr us))) #f)))
(define (sp-pair-cp hi lo) (+ 65536 (+ (* (- hi 55296) 1024) (- lo 56320))))   ; 10 bits per unit
(define (sp-unit-cps us)                           ; code units to code points, surrogate pairs joined
  (cond ((%null? us) us)
        ((sp-pair-here? us) (%cons (sp-pair-cp (%car us) (%car (%cdr us))) (sp-unit-cps (%cdr (%cdr us)))))
        (else (%cons (%car us) (sp-unit-cps (%cdr us))))))
(define (sp-scalar cp)                             ; a lone surrogate has no UTF-8 form: U+FFFD instead
  (if (if (sp-high? cp) #t (sp-low? cp)) 65533 cp))
(define (sp-utf8-byte cp n i)                      ; byte i of the n-byte UTF-8 form of cp
  (let ((sh (* 6 (- (- n 1) i))))
    (if (= i 0) (+ (nth (quote (0 192 224 240)) (- n 1)) (%shr cp sh)) (+ 128 (%and (%shr cp sh) 63)))))
(define (sp-utf8 cp acc)                           ; cp's UTF-8 bytes pushed onto acc, in order
  (let ((n (cond ((< cp 128) 1) ((< cp 2048) 2) ((< cp 65536) 3) (else 4))))
    (sp-utf8-push cp n 0 acc)))
(define (sp-utf8-push cp n i acc)
  (if (= i n) acc (sp-utf8-push cp n (+ i 1) (%cons (sp-utf8-byte cp n i) acc))))
(define (sp-cps-acc cps acc)                       ; code points as UTF-8 onto acc
  (if (%null? cps) acc (sp-cps-acc (%cdr cps) (sp-utf8 (sp-scalar (%car cps)) acc))))
(define (sp-unit16 v) (%and (to-int32 v) 65535))   ; ToUint16
(define (sp-code-point-arg v)                      ; ToNumber, which must be an integer in 0..U+10FFFF
  (let ((n (to-number v)))
    (cond ((int? n) (if (if (<= 0 n) (<= n SP-CP-MAX) #f) n (throw-range (quote invalid-code-point))))
          ((if (nan? n) #f (fintegral? n)) (sp-code-point-arg (%f2i n)))
          (else (throw-range (quote invalid-code-point))))))
; the characters of s from unit k on: each one UTF-8 character (lead byte and its continuation bytes)
(define (sp-char-width lead) (cond ((< lead 192) 1) ((< lead 224) 2) ((< lead 240) 3) (else 4)))
(define (sp-chars s k)
  (let ((c (sp-unit s k)))
    (if (< c 0) (quote ()) (let ((e (+ k (sp-char-width c)))) (%cons (sp-cut s k e) (sp-chars s e))))))

; ---- String(value), String.fromCharCode, fromCodePoint, raw ----
(define (sp-construct this args nt)
  (let ((s (cond ((%null? args) EMPTY)
                 ((if (%null? nt) (jsym? (arg args 0)) #f) (symbol-text (arg args 0)))
                 (else (to-string (arg args 0))))))
    (if (%null? nt) s (let ((o (wrap-prim s))) (begin (%store o 1 (proto-from nt STRP)) o)))))
(define (sp-from-char-code this args nt) (tbuild (sp-cps-acc (sp-unit-cps (map sp-unit16 args)) (quote ()))))
(define (sp-from-code-point this args nt) (tbuild (sp-cps-acc (map sp-code-point-arg args) (quote ()))))
(define (sp-raw-go lit n i subs acc)               ; literal i, then substitution i while any are left
  (let ((acc1 (tpush (to-string (js-get lit i)) acc)))
    (cond ((= (+ i 1) n) (tbuild acc1))
          ((%null? subs) (sp-raw-go lit n (+ i 1) subs acc1))
          (else (sp-raw-go lit n (+ i 1) (%cdr subs) (tpush (to-string (%car subs)) acc1))))))
(define (sp-raw this args nt)
  (let* ((cooked (to-object (arg args 0))) (lit (to-object (js-get cooked (quote raw))))
         (n (sp-length (js-get lit (quote length)))))
    (if (< n 1) EMPTY (sp-raw-go lit n 0 (rest-of args) (quote ())))))

; ---- String.prototype: value, characters, searching ----
(define (sp-to-string this args nt) (this-string this))
(define (sp-char-cut s k)                          ; the whole character at unit k; a lone continuation byte is U+FFFD
  (let ((c (tcode s k)))
    (if (if (<= 128 c) (< c 192) #f) (tbuild (sp-utf8 65533 (quote ()))) (sp-cut s k (+ k (sp-char-width c))))))
(define (sp-char-at this args nt)
  (let* ((s (sp-str this)) (k (sp-known (sp-int (arg args 0)) (sp-len s))))
    (if (< k 0) EMPTY (sp-char-cut s k))))
(define (sp-char-code-at this args nt)
  (let* ((s (sp-str this)) (k (sp-known (sp-int (arg args 0)) (sp-len s))))
    (if (< k 0) NOTNUM (sp-unit s k))))
(define (sp-code-point-at this args nt)            ; the code point of the character at the index (index in bytes)
  (let* ((s (sp-str this)) (k (sp-known (sp-int (arg args 0)) (sp-len s))))
    (if (< k 0) (quote ()) (sp-cp-of s k (tcode s k)))))
(define (sp-at this args nt)
  (let* ((s (sp-str this)) (n (sp-len s)) (i (sp-int (arg args 0)))
         (k (sp-known (if (int? i) (if (< i 0) (+ n i) i) i) n)))
    (if (< k 0) (quote ()) (sp-char-cut s k))))
(define (sp-index-of this args nt)
  (let* ((s (sp-str this)) (p (to-string (arg args 0))) (k (sp-pos (arg args 1) (sp-len s))))
    (tfind s p k)))
(define (sp-last-index-of this args nt)
  (let* ((s (sp-str this)) (p (to-string (arg args 0))) (n (sp-len s)))
    (tfind-last s p (sp-last-pos (arg args 1) n))))
(define (sp-includes this args nt)
  (let* ((s (sp-str this)) (p (sp-search-text (arg args 0))) (k (sp-pos (arg args 1) (sp-len s))))
    (bool (<= 0 (tfind s p k)))))
(define (sp-starts-with this args nt)
  (let* ((s (sp-str this)) (p (sp-search-text (arg args 0))) (k (sp-pos (arg args 1) (sp-len s))))
    (bool (tmatch-at s p k 0 (tlen p)))))
(define (sp-ends-with this args nt)
  (let* ((s (sp-str this)) (p (sp-search-text (arg args 0))) (n (sp-len s))
         (e (if (%null? (arg args 1)) n (sp-pos (arg args 1) n))) (k (- e (tlen p))))
    (bool (if (< k 0) 0 (tmatch-at s p k 0 (tlen p))))))
(define (sp-locale-compare this args nt) (tcmp (sp-str this) (to-string (arg args 0))))
(define (sp-normalize this args nt)                ; ASCII is its own normal form; non-ASCII is not normalized yet
  (let* ((s (sp-str this)) (f (if (%null? (arg args 0)) (quote NFC) (to-string (arg args 0)))))
    (case f ((NFC NFD NFKC NFKD) s) (else (throw-range (quote invalid-normalization-form))))))
(define (sp-is-well-formed this args nt) (sp-str this) #t)   ; every string here is valid UTF-8, so well formed
(define (sp-to-well-formed this args nt) (sp-str this))

; ---- String.prototype: pieces ----
(define (sp-slice this args nt)
  (let* ((s (sp-str this)) (n (sp-len s)) (a (sp-rel (arg args 0) n))
         (b (if (%null? (arg args 1)) n (sp-rel (arg args 1) n))))
    (sp-cut s a b)))
(define (sp-substring this args nt)
  (let* ((s (sp-str this)) (n (sp-len s)) (a (sp-pos (arg args 0) n))
         (b (if (%null? (arg args 1)) n (sp-pos (arg args 1) n))))
    (if (< b a) (sp-cut s b a) (sp-cut s a b))))
(define (sp-substr this args nt)
  (let* ((s (sp-str this)) (n (sp-len s)) (a (sp-rel (arg args 0) n))
         (cnt (if (%null? (arg args 1)) n (sp-clip (sp-int (arg args 1)) n))))
    (sp-cut s a (+ a cnt))))
(define (sp-concat this args nt) (tjoin (%cons (sp-str this) (map to-string args)) EMPTY))
(define (sp-repeat this args nt)
  (let* ((s (sp-str this)) (n (sp-int (arg args 0))))
    (if (if (int? n) (<= 0 n) #f) (trep s n EMPTY) (throw-range (quote invalid-count-value)))))
(define (sp-pad this args start?)
  (let* ((s (sp-str this)) (n (sp-length (arg args 0)))
         (fill (if (%null? (arg args 1)) " " (to-string (arg args 1)))))
    (tpad s n fill start?)))
(define (sp-pad-start this args nt) (sp-pad this args #t))
(define (sp-pad-end this args nt) (sp-pad this args #f))
(define (sp-ws-e2 b c)                             ; U+2000..U+200A, U+2028, U+2029, U+202F, U+205F
  (cond ((if (= b 128) (if (<= 128 c) (<= c 138) #f) #f) 3)
        ((if (= b 128) (if (<= 168 c) (<= c 169) #f) #f) 3)
        ((if (= b 128) (= c 175) #f) 3)
        ((if (= b 129) (= c 159) #f) 3)
        (else 0)))
(define (sp-ws-width s k)                         ; byte length of the whitespace character at k, 0 if none
  (let ((c (tcode s k)))
    (cond ((< c 0) 0)
          ((< c 128) (if (tascii-space? c) 1 0))
          ((= c 194) (if (= (tcode s (+ k 1)) 160) 2 0))
          ((= c 225) (if (if (= (tcode s (+ k 1)) 154) (= (tcode s (+ k 2)) 128) #f) 3 0))
          ((= c 226) (sp-ws-e2 (tcode s (+ k 1)) (tcode s (+ k 2))))
          ((= c 227) (if (if (= (tcode s (+ k 1)) 128) (= (tcode s (+ k 2)) 128) #f) 3 0))
          ((= c 239) (if (if (= (tcode s (+ k 1)) 187) (= (tcode s (+ k 2)) 191) #f) 3 0))
          (else 0))))
(define (sp-skip-ws s k) (let ((w (sp-ws-width s k))) (if (= w 0) k (sp-skip-ws s (+ k w)))))
(define (sp-end-go s k e)                          ; e: the end of the last non-space character at or before k
  (let ((c (tcode s k)))
    (if (< c 0) e
        (let ((w (sp-ws-width s k)))
          (if (= w 0) (let ((cw (sp-char-width c))) (sp-end-go s (+ k cw) (+ k cw)))
              (sp-end-go s (+ k w) e))))))
(define (sp-trim this args nt) (let ((s (sp-str this))) (sp-cut s (sp-skip-ws s 0) (sp-end-go s 0 0))))
(define (sp-trim-start this args nt) (let ((s (sp-str this))) (sp-cut s (sp-skip-ws s 0) (sp-len s))))
(define (sp-trim-end this args nt) (let ((s (sp-str this))) (sp-cut s 0 (sp-end-go s 0 0))))
; ---- case mapping: Latin-1, Greek, Cyrillic (basic and the paired extended blocks), final sigma ----
(define (sp-in? c lo hi) (if (<= lo c) (<= c hi) #f))
(define (sp-cp-of s k c)                           ; the code point of the character at byte k, lead byte c
  (let ((w (sp-char-width c)))
    (cond ((= w 1) c)
          ((= w 2) (+ (* (- c 192) 64) (- (tcode s (+ k 1)) 128)))
          ((= w 3) (+ (* (- c 224) 4096) (+ (* (- (tcode s (+ k 1)) 128) 64) (- (tcode s (+ k 2)) 128))))
          (else (+ (* (- c 240) 262144) (+ (* (- (tcode s (+ k 1)) 128) 4096)
                                           (+ (* (- (tcode s (+ k 2)) 128) 64) (- (tcode s (+ k 3)) 128))))))))
(define (sp-cps-of s k acc)                        ; the code points of s from byte k on, reversed onto acc
  (let ((c (tcode s k)))
    (if (< c 0) acc (sp-cps-of s (+ k (sp-char-width c)) (%cons (sp-cp-of s k c) acc)))))
(define (sp-lower-accent c)                        ; Greek accented capitals
  (case c ((902) 940) ((904) 941) ((905) 942) ((906) 943) ((908) 972) ((910) 973) ((911) 974) (else c)))
(define (sp-upper-accent c)
  (case c ((940) 902) ((941) 904) ((942) 905) ((943) 906) ((972) 908) ((973) 910) ((974) 911) (else c)))
(define (sp-lower-cp c)                            ; simple lowercase mapping (final sigma is decided by the walk)
  (cond ((sp-in? c 65 90) (+ c 32))
        ((sp-in? c 192 222) (if (= c 215) c (+ c 32)))
        ((= c 376) 255)
        ((sp-in? c 913 929) (+ c 32))
        ((sp-in? c 931 939) (+ c 32))
        ((sp-in? c 1024 1039) (+ c 80))
        ((sp-in? c 1040 1071) (+ c 32))
        ((if (sp-in? c 1120 1153) (= 0 (%rem c 2)) (if (sp-in? c 1162 1215) (= 0 (%rem c 2)) #f)) (+ c 1))
        (else (sp-lower-accent c))))
(define (sp-upper-cp c)
  (cond ((sp-in? c 97 122) (- c 32))
        ((sp-in? c 224 254) (if (= c 247) c (- c 32)))
        ((= c 255) 376)
        ((= c 181) 924)
        ((sp-in? c 945 961) (- c 32))
        ((= c 962) 931)
        ((sp-in? c 963 971) (- c 32))
        ((sp-in? c 1072 1103) (- c 32))
        ((sp-in? c 1104 1119) (- c 80))
        ((if (sp-in? c 1121 1153) (= 1 (%rem c 2)) (if (sp-in? c 1163 1215) (= 1 (%rem c 2)) #f)) (- c 1))
        (else (sp-upper-accent c))))
(define (sp-ignorable? c) (case c ((39 46 58 173 183 8217) #t) (else #f)))   ; ' . : soft hyphen, middle dot, U+2019
(define (sp-cased? c)                              ; a letter with a case mapping (sharp s counts)
  (cond ((= c 223) 1)
        ((= (sp-lower-cp c) c) (if (= (sp-upper-cp c) c) 0 1))
        (else 1)))
(define (sp-next-cased? xs)                        ; the next non-ignorable character after a sigma is cased
  (cond ((%null? xs) 0)
        ((sp-ignorable? (%car xs)) (sp-next-cased? (%cdr xs)))
        (else (sp-cased? (%car xs)))))
(define (sp-case-emit c rest prev upper? acc)      ; the code points c maps to, pushed onto acc
  (cond (upper? (if (= c 223) (%cons 83 (%cons 83 acc)) (%cons (sp-upper-cp c) acc)))
        ((= c 931) (%cons (if (if prev (if (sp-next-cased? rest) 0 1) 0) 962 963) acc))
        (else (%cons (sp-lower-cp c) acc))))
(define (sp-case-go cps prev upper? acc)           ; prev: the last non-ignorable character was cased
  (if (%null? cps) acc
      (let ((c (%car cps)) (rest (%cdr cps)))
        (sp-case-go rest (if (sp-ignorable? c) prev (sp-cased? c)) upper?
                    (sp-case-emit c rest prev upper? acc)))))
(define (sp-case-text s upper?)                    ; s with every character case-mapped, as UTF-8
  (tbuild (sp-cps-acc (rev-onto (sp-case-go (rev-onto (sp-cps-of s 0 (quote ())) (quote ())) 0 upper? (quote ())) (quote ()))
                      (quote ()))))
(define (sp-upper this args nt) (sp-case-text (sp-str this) #t))
(define (sp-lower this args nt) (sp-case-text (sp-str this) #f))
(define (sp-iterate this args nt) (array-iterator (mkarray (sp-chars (sp-str this) 0)) (quote values)))

; ---- String.prototype: the Symbol protocols and the string forms of match, replace, split ----
(define (sp-match this args nt) (sp-by-protocol (coercible this) (arg args 0) SYM-MATCH (quote ())))
(define (sp-search this args nt) (sp-by-protocol (coercible this) (arg args 0) SYM-SEARCH (quote ())))
(define (sp-match-all this args nt)
  (let ((o (coercible this)) (re (arg args 0)))
    (begin (sp-check-global re) (sp-by-protocol o re SYM-MATCHALL "g"))))
(define (sp-replace-by this args all?)             ; replace (first match) and replaceAll (every match)
  (let* ((o (coercible this)) (pat (arg args 0)) (rep (arg args 1)))
    (begin (if all? (sp-check-global pat) 0)
           (let ((m (sp-method pat SYM-REPLACE)))
             (if (%null? m)
                 (let* ((s (to-string o)) (ps (to-string pat)) (r (if (callable? rep) rep (to-string rep))))
                   (sp-splice s ps r (sp-positions s ps 0 all?)))
                 (js-call m pat (list o rep)))))))
(define (sp-replace this args nt) (sp-replace-by this args #f))
(define (sp-replace-all this args nt) (sp-replace-by this args #t))
(define (sp-split this args nt)
  (let* ((o (coercible this)) (sep (arg args 0)) (lim (arg args 1)) (m (sp-method sep SYM-SPLIT)))
    (if (%null? m)
        (let* ((s (to-string o)) (n (if (%null? lim) SP-UINT32-MAX (to-uint32 lim))) (r (to-string sep)))
          (sp-split-by s sep r n))
        (js-call m sep (list o lim)))))

; ---- the tables: one row (NAME LENGTH RUN) per builtin ----
(define (sp-proto-rows)
  (list (list (quote toString) 0 sp-to-string) (list (quote valueOf) 0 sp-to-string)
        (list (quote charAt) 1 sp-char-at) (list (quote charCodeAt) 1 sp-char-code-at)
        (list (quote codePointAt) 1 sp-code-point-at) (list (quote at) 1 sp-at)
        (list (quote indexOf) 1 sp-index-of) (list (quote lastIndexOf) 1 sp-last-index-of)
        (list (quote includes) 1 sp-includes) (list (quote startsWith) 1 sp-starts-with)
        (list (quote endsWith) 1 sp-ends-with) (list (quote localeCompare) 1 sp-locale-compare)
        (list (quote normalize) 0 sp-normalize) (list (quote isWellFormed) 0 sp-is-well-formed)
        (list (quote toWellFormed) 0 sp-to-well-formed)
        (list (quote slice) 2 sp-slice) (list (quote substring) 2 sp-substring) (list (quote substr) 2 sp-substr)
        (list (quote concat) 1 sp-concat) (list (quote repeat) 1 sp-repeat)
        (list (quote padStart) 1 sp-pad-start) (list (quote padEnd) 1 sp-pad-end)
        (list (quote trim) 0 sp-trim) (list (quote trimStart) 0 sp-trim-start) (list (quote trimEnd) 0 sp-trim-end)
        (list (quote toLowerCase) 0 sp-lower) (list (quote toUpperCase) 0 sp-upper)
        (list (quote toLocaleLowerCase) 0 sp-lower) (list (quote toLocaleUpperCase) 0 sp-upper)
        (list (quote match) 1 sp-match) (list (quote matchAll) 1 sp-match-all) (list (quote search) 1 sp-search)
        (list (quote replace) 2 sp-replace) (list (quote replaceAll) 2 sp-replace-all) (list (quote split) 2 sp-split)))
(define (sp-static-rows)
  (list (list (quote fromCharCode) 1 sp-from-char-code) (list (quote fromCodePoint) 1 sp-from-code-point)
        (list (quote raw) 1 sp-raw)))
(define (install-string g)
  (let ((S (ctor g (quote String) 1 STRP sp-construct)))
    (begin (def-rows STRP (sp-proto-rows))
           (def-rows S (sp-static-rows))
           (def-data STRP SYM-ITER (native "[Symbol.iterator]" 0 sp-iterate) 5)
           (def-data STRP (quote trimLeft) (js-get STRP (quote trimStart)) 5)
           (def-data STRP (quote trimRight) (js-get STRP (quote trimEnd)) 5)
           S)))
