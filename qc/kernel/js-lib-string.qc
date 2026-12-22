; js-lib-string.qc: String, String.fromCharCode/fromCodePoint/raw and String.prototype on js.qc's object model.
; A string is a symbol of UTF-8 bytes. Lengths and indexes are UTF-16 units through lib/u16.qc (u16-len, u16-at,
; cp-at, u16-slice, u16->byte, byte->u16, str-of-cps). Byte-level helpers (replace, split by regexp protocol,
; trim, case mapping) work on bytes and say so. Every builtin is a row (bi NAME LENGTH THIS ARGS ALGO, js-lib.qc).

(define SP-UINT32-MAX 4294967295)                  ; the default split limit (2^32 - 1)
(define SP-CP-MAX 1114111)                         ; U+10FFFF, the last code point
(define SP-MAX-SAFE 9007199254740991)

; ---- index space: units ----
(define (sp-len s) (u16-len s))                    ; length in units
(define (sp-unit s i) (u16-at s i))                ; unit i, -1 past the end
(define (sp-cut s a b) (u16-slice s a b))          ; units [a, b), clamped; b <= a gives ""
(define (sp-ch t) (tcode t 0))                     ; byte 0 of t (byte level: the template's "$" and friends)

; ---- positions: ToIntegerOrInfinity results (converted by the row) into indexes ----
(define (sp-fix n) (if (int? n) n (if (%feq n 0.0) 0 n)))   ; -0 is 0; inf stays a float
(define (sp-clip n len) (cond ((int? n) (tclip n 0 len)) ((%flt n 0.0) 0) (else len)))   ; n in [0, len]
(define (sp-rel n len)                             ; slice-style: a negative position counts back from len
  (let ((m (sp-fix n))) (if (int? m) (sp-clip (if (< m 0) (+ len m) m) len) (sp-clip m len))))
(define (sp-known n len) (if (int? n) (if (<= 0 n) (if (< n len) n -1) -1) -1))   ; the index n, or -1 past s
(define (sp-to-len n)                              ; ToLength of an integer or infinity
  (cond ((int? n) (if (< n 0) 0 (if (< SP-MAX-SAFE n) SP-MAX-SAFE n))) ((%flt n 0.0) 0) (else SP-MAX-SAFE)))
(define (sp-int v) (sp-fix (to-integer v)))        ; ToIntegerOrInfinity of a raw value
(define (sp-length v) (sp-to-len (sp-int v)))      ; ToLength of a raw value

; the unit index of byte-position p (a search hit in bytes) and a unit index as the first byte at or after it
(define (sp-find s p k)                            ; first unit index >= k where p occurs, or -1
  (if (sp-has-surrogate? p) (sp-find-units s p k (- (sp-len s) (sp-len p)) (sp-len p))
      (let ((b (tfind s p (u16->byte s k)))) (if (< b 0) -1 (byte->u16 s b)))))
; a pattern with a surrogate code unit is matched by units: a lone half may sit inside a stored pair
(define (sp-has-surrogate? p) (sp-surr-go p 0))
(define (sp-surr-go p k)
  (let ((c (tcode p k)))
    (cond ((< c 0) 0) ((if (= c 237) (sp-in? (tcode p (+ k 1)) 160 191) 0) 1) (else (sp-surr-go p (+ k 1))))))
(define (sp-unit-match s k p j m)                  ; units j..m-1 of p equal the units at k+j.. of s
  (if (<= m j) 1 (if (= (u16-at s (+ k j)) (u16-at p j)) (sp-unit-match s k p (+ j 1) m) 0)))
(define (sp-find-units s p k last m)               ; first unit index in k..last where p matches, or -1
  (cond ((< last k) -1) ((sp-unit-match s k p 0 m) k) (else (sp-find-units s p (+ k 1) last m))))
(define (sp-find-last-units s p k m)               ; last unit index at k or below where p matches, or -1
  (cond ((< k 0) -1) ((sp-unit-match s k p 0 m) k) (else (sp-find-last-units s p (- k 1) m))))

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

; ---- replacement and splitting: byte positions inside, unit positions for callbacks ----
(define (sp-escape d matched s pos)                ; what "$" followed by byte d stands for, () if not an escape
  (cond ((= d (sp-ch "$")) "$") ((= d (sp-ch "&")) matched)
        ((= d (sp-ch "`")) (tsub s 0 pos))
        ((= d (sp-ch "'")) (tsub s (+ pos (tlen matched)) (tlen s)))
        (else (quote ()))))
(define (sp-expand-go tpl matched s pos k acc)     ; GetSubstitution with no captures, from byte k on
  (let* ((c (tcode tpl k))
         (e (if (= c (sp-ch "$")) (sp-escape (tcode tpl (+ k 1)) matched s pos) (quote ()))))
    (cond ((< c 0) acc)
          ((%null? e) (sp-expand-go tpl matched s pos (+ k 1) (%cons c acc)))
          (else (sp-expand-go tpl matched s pos (+ k 2) (tpush e acc))))))
(define (sp-expand tpl matched s pos) (tbuild (sp-expand-go tpl matched s pos 0 (quote ()))))
; the byte positions of pat in s from byte k on: every one (all?) or only the first
(define (sp-positions s pat k all?)
  (let ((p (tfind s pat k)))
    (cond ((< p 0) (quote ()))
          ((not all?) (list p))
          (else (%cons p (sp-positions s pat (+ p (if (< 0 (tlen pat)) (tlen pat) (u16-bw (%symbyte s p)))) all?))))))
(define (sp-replacement s pat rep p)               ; a function is called with (match, unit position, s); a template expands
  (if (callable? rep) (to-string (js-call rep (quote ()) (list pat (byte->u16 s p) s))) (sp-expand rep pat s p)))
(define (sp-splice-go s pat rep ps k acc)          ; s with each match at ps replaced; k is where the next piece starts
  (if (%null? ps) (tpush-range s k (tlen s) acc)
      (let ((p (%car ps)))
        (sp-splice-go s pat rep (%cdr ps) (+ p (tlen pat))
                      (tpush (sp-replacement s pat rep p) (tpush-range s k p acc))))))
(define (sp-splice s pat rep ps) (tbuild (sp-splice-go s pat rep ps 0 (quote ()))))
(define (sp-take xs n) (if (if (%null? xs) #t (< n 1)) (quote ()) (%cons (%car xs) (sp-take (%cdr xs) (- n 1)))))
; the units of s as pieces, reversed onto acc (a four-byte character gives its high and low halves)
(define (sp-unit-pieces s p acc)
  (let ((c (%symbyte s p)))
    (if (< c 0) acc
        (if (< c 240) (sp-unit-pieces s (+ p (u16-bw c)) (%cons (tsub s p (+ p (u16-bw c))) acc))
            (let ((cp (u16-cp-at-byte s p c)))
              (sp-unit-pieces s (+ p 4) (%cons (u16-cp-str (u16-lo cp)) (%cons (u16-cp-str (u16-hi cp)) acc))))))))
(define (sp-split-by s sep r lim)                  ; split(sep, lim); r is ToString(sep)
  (cond ((= lim 0) (mkarray (quote ())))
        ((%null? sep) (mkarray (list s)))
        ((= (%byte-len r) 0) (mkarray (sp-take (rev-onto (sp-unit-pieces s 0 (quote ())) (quote ())) lim)))
        (else (mkarray (sp-take (tsplit s r) lim)))))

; ---- code points: UTF-8 of a code point (lone surrogates keep their 3-byte form), and the byte widths ----
(define (sp-utf8 cp acc) (u16-utf8-push cp acc))   ; cp's UTF-8 bytes pushed onto acc (reversed, as tbuild wants)
(define (sp-char-width lead) (cond ((< lead 192) 1) ((< lead 224) 2) ((< lead 240) 3) (else 4)))
(define (sp-unit16 v) (%and (to-int32 v) 65535))   ; ToUint16
(define (sp-code-point-arg v)                      ; ToNumber, which must be an integer in 0..U+10FFFF
  (let ((n (to-number v)))
    (cond ((int? n) (if (if (<= 0 n) (<= n SP-CP-MAX) #f) n (throw-range (quote invalid-code-point))))
          ((if (nan? n) #f (fintegral? n)) (sp-code-point-arg (%f2i n)))
          (else (throw-range (quote invalid-code-point))))))

; ---- String(value) and the static functions ----
(define (sp-construct this args nt)
  (let ((s (cond ((%null? args) EMPTY)
                 ((if (%null? nt) (jsym? (arg args 0)) #f) (symbol-text (arg args 0)))
                 (else (to-string (arg args 0))))))
    (if (%null? nt) s (let ((o (wrap-prim s))) (begin (%store o 1 (proto-from nt STRP)) o)))))
(define (sp-from-char-code this xs) (str-of-units (map sp-unit16 xs)))
(define (sp-from-code-point this xs) (str-of-cps (map sp-code-point-arg xs)))
(define (sp-raw-go lit n i subs acc)               ; literal i, then substitution i while any are left
  (let ((acc1 (tpush (to-string (js-get lit i)) acc)))
    (cond ((= (+ i 1) n) (tbuild acc1))
          ((%null? subs) (sp-raw-go lit n (+ i 1) subs acc1))
          (else (sp-raw-go lit n (+ i 1) (%cdr subs) (tpush (to-string (%car subs)) acc1))))))
(define (sp-raw this tpl subs)                     ; tpl is ToObject(template)
  (let* ((lit (to-object (js-get tpl (quote raw)))) (n (sp-length (js-get lit (quote length)))))
    (if (< n 1) EMPTY (sp-raw-go lit n 0 subs (quote ())))))

; ---- String.prototype: value, characters, searching (the algorithms; the rows convert this and arguments) ----
(define (sp-iterate this args nt)                  ; by code point: a lone surrogate pair is one character
  (array-iterator (mkarray (sp-chars (sp-str this) 0)) (quote values)))
(define (sp-pair-end s p e)                        ; e: the end of the character at p; a high then a low surrogate join
  (if (if (= (%symbyte s p) 237) (if (sp-in? (%symbyte s (+ p 1)) 160 175)
                                     (if (= (%symbyte s e) 237) (sp-in? (%symbyte s (+ e 1)) 176 191) 0) 0) 0)
      (+ e 3) e))
(define (sp-chars s p)                             ; the characters of s from byte p on, as strings
  (let ((c (%symbyte s p)))
    (if (< c 0) (quote ())
        (let ((e (sp-pair-end s p (+ p (u16-bw c)))))
          (%cons (tsub s p e) (sp-chars s e))))))
(define (sp-char-at t k)
  (let ((j (sp-known (sp-fix k) (sp-len t)))) (if (< j 0) EMPTY (sp-cut t j (+ j 1)))))
(define (sp-char-code-at t k)
  (let ((j (sp-known (sp-fix k) (sp-len t)))) (if (< j 0) NOTNUM (sp-unit t j))))
(define (sp-code-point-at t k)                     ; the code point at the unit index (undefined past the end)
  (let ((j (sp-known (sp-fix k) (sp-len t)))) (if (< j 0) (quote ()) (%car (cp-at t j)))))
(define (sp-at t k)
  (let* ((n (sp-len t)) (i (sp-fix k)) (j (sp-known (if (int? i) (if (< i 0) (+ n i) i) i) n)))
    (if (< j 0) (quote ()) (sp-cut t j (+ j 1)))))
(define (sp-index-of t p k) (sp-find t p (sp-clip (sp-fix k) (sp-len t))))
(define (sp-last-index-of t p x)                   ; lastIndexOf: NaN (or no position) means the end
  (let* ((n (sp-len t)) (m (sp-len p)) (k (if (nan? x) n (sp-clip (sp-fix (to-integer x)) n)))
         (top (if (< k (- n m)) k (- n m))))
    (if (sp-has-surrogate? p) (sp-find-last-units t p top m)
        (let ((b (tfind-last t p (u16->byte t top)))) (if (< b 0) -1 (byte->u16 t b))))))
(define (sp-includes t a b)
  (let ((p (sp-search-text a))) (bool (<= 0 (sp-find t p (sp-clip (sp-int b) (sp-len t)))))))
(define (sp-match-at t p k)                        ; p occurs in t at unit k (k in range)
  (if (sp-has-surrogate? p) (sp-unit-match t k p 0 (sp-len p))
      (tmatch-at t p (u16->byte t k) 0 (tlen p))))
(define (sp-starts-with t a b)
  (let* ((p (sp-search-text a)) (k (sp-clip (sp-int b) (sp-len t))))
    (bool (sp-match-at t p k))))
(define (sp-ends-with t a b)
  (let* ((p (sp-search-text a)) (n (sp-len t))
         (e (if (%null? b) n (sp-clip (sp-int b) n))) (k (- e (sp-len p))))
    (bool (if (< k 0) 0 (sp-match-at t p k)))))
(define (sp-locale-compare t u) (tcmp t u))
(define (sp-normalize s f)                         ; ASCII is its own normal form; non-ASCII is not normalized yet
  (let ((g (if (%null? f) (quote NFC) f)))
    (case g ((NFC NFD NFKC NFKD) s) (else (throw-range (quote invalid-normalization-form))))))
(define (sp-is-well-formed s) (bool (sp-wf-go s 0)))
(define (sp-wf-go s p)                             ; 1 when no lone surrogate lies at or after byte p
  (let ((c (%symbyte s p)))
    (cond ((< c 0) 1)
          ((if (= c 237) (sp-in? (%symbyte s (+ p 1)) 160 191) 0)
           (if (if (= c 237) (sp-in? (%symbyte s (+ p 1)) 160 175) 0)
               (if (= (sp-pair-end s p (+ p 3)) (+ p 6)) (sp-wf-go s (+ p 6)) 0) 0))
          (else (sp-wf-go s (+ p (u16-bw c)))))))
(define (sp-to-well-formed s) (tjoin (rev-onto (sp-wf-pieces s 0 (quote ())) (quote ())) EMPTY))
(define (sp-wf-pieces s p acc)                     ; the pieces of s, each lone surrogate replaced by U+FFFD
  (let ((c (%symbyte s p)))
    (cond ((< c 0) acc)
          ((if (= c 237) (sp-in? (%symbyte s (+ p 1)) 160 191) 0)
           (let ((e (sp-pair-end s p (+ p 3))))
             (if (= e (+ p 6)) (sp-wf-pieces s e (%cons (tsub s p e) acc))
                 (sp-wf-pieces s (+ p 3) (%cons (u16-cp-str 65533) acc)))))
          (else (let ((e (+ p (u16-bw c)))) (sp-wf-pieces s e (%cons (tsub s p e) acc)))))))

; ---- String.prototype: pieces ----
(define (sp-slice t a b)
  (let* ((n (sp-len t)) (x (sp-rel a n)) (y (if (%null? b) n (sp-rel b n)))) (sp-cut t x y)))
(define (sp-substring t a b)
  (let* ((n (sp-len t)) (x (sp-clip (sp-fix a) n)) (y (if (%null? b) n (sp-clip (sp-fix b) n))))
    (if (< y x) (sp-cut t y x) (sp-cut t x y))))
(define (sp-substr t a b)
  (let* ((n (sp-len t)) (x (sp-rel a n)) (cnt (if (%null? b) n (sp-clip (sp-fix b) n))))
    (sp-cut t x (+ x cnt))))
(define (sp-concat s xs) (tjoin (%cons s (map to-string xs)) EMPTY))
(define (sp-repeat s n)
  (let ((m (sp-fix n)))
    (if (if (int? m) (<= 0 m) #f) (trep s m EMPTY) (throw-range (quote invalid-count-value)))))
(define (sp-fill units fl)                         ; the first `units` units of fl repeated
  (let* ((flen (sp-len fl)) (reps (/ (+ units (- flen 1)) flen)))
    (sp-cut (trep fl reps EMPTY) 0 units)))
(define (sp-pad s n fill start?)                   ; JS padStart/padEnd; fill defaults to " "; "" fill or n <= len gives s
  (let* ((len (sp-len s)) (fl (if (%null? fill) " " fill)))
    (if (if (<= n len) 1 (= (sp-len fl) 0)) s
        (let ((pad (sp-fill (- n len) fl)))
          (if start? (%symcat pad s) (%symcat s pad))))))
(define (sp-pad-start s n fill) (sp-pad s (sp-to-len n) fill #t))
(define (sp-pad-end s n fill) (sp-pad s (sp-to-len n) fill #f))

; ---- whitespace and trimming: byte level (whitespace is found by its UTF-8 bytes) ----
(define (sp-in? c lo hi) (if (<= lo c) (<= c hi) #f))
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
(define (sp-trim s) (tsub s (sp-skip-ws s 0) (sp-end-go s 0 0)))
(define (sp-trim-start s) (tsub s (sp-skip-ws s 0) (tlen s)))
(define (sp-trim-end s) (tsub s 0 (sp-end-go s 0 0)))

; ---- case mapping: Latin-1, Greek, Cyrillic (basic and the paired extended blocks), final sigma ----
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
(define (sp-case-text s upper?)                    ; s with every character case-mapped; lone surrogates stay
  (str-of-cps (rev-onto (sp-case-go (rev-onto (sp-cps-of s 0 (quote ())) (quote ())) 0 upper? (quote ())) (quote ()))))
(define (sp-upper s) (sp-case-text s #t))
(define (sp-lower s) (sp-case-text s #f))

; ---- String.prototype: the Symbol protocols and the string forms of match, replace, split ----
(define (sp-match o re) (sp-by-protocol (coercible o) re SYM-MATCH (quote ())))
(define (sp-search o re) (sp-by-protocol (coercible o) re SYM-SEARCH (quote ())))
(define (sp-match-all o re)
  (begin (sp-check-global re) (sp-by-protocol (coercible o) re SYM-MATCHALL "g")))
(define (sp-replace-by o pat rep all?)             ; replace (first match) and replaceAll (every match)
  (begin (if all? (sp-check-global pat) 0)
         (let ((m (sp-method pat SYM-REPLACE)))
           (if (%null? m)
               (let* ((s (to-string (coercible o))) (ps (to-string pat)) (r (if (callable? rep) rep (to-string rep))))
                 (sp-splice s ps r (sp-positions s ps 0 all?)))
               (js-call m pat (list o rep))))))
(define (sp-replace o pat rep) (sp-replace-by o pat rep #f))
(define (sp-replace-all o pat rep) (sp-replace-by o pat rep #t))
(define (sp-split o sep lim)
  (let ((m (sp-method sep SYM-SPLIT)))
    (if (%null? m)
        (let* ((s (to-string (coercible o))) (n (if (%null? lim) SP-UINT32-MAX (to-uint32 lim))) (r (to-string sep)))
          (sp-split-by s sep r n))
        (js-call m sep (list o lim)))))

; ---- the builtins as rows: (bi NAME LENGTH THIS ARGS ALGO) ----
(define (sp-proto-rows)
  (list (bi "toString" 0 (quote any) (quote ()) this-string)
        (bi "valueOf" 0 (quote any) (quote ()) this-string)
        (bi "charAt" 1 (quote string) (quote (int)) sp-char-at)
        (bi "charCodeAt" 1 (quote string) (quote (int)) sp-char-code-at)
        (bi "codePointAt" 1 (quote string) (quote (int)) sp-code-point-at)
        (bi "at" 1 (quote string) (quote (int)) sp-at)
        (bi "indexOf" 1 (quote string) (quote (str int)) sp-index-of)
        (bi "lastIndexOf" 1 (quote string) (quote (str num)) sp-last-index-of)
        (bi "includes" 1 (quote string) (quote (any any)) sp-includes)
        (bi "startsWith" 1 (quote string) (quote (any any)) sp-starts-with)
        (bi "endsWith" 1 (quote string) (quote (any any)) sp-ends-with)
        (bi "localeCompare" 1 (quote string) (quote (str)) sp-locale-compare)
        (bi "normalize" 0 (quote string) (quote (opt-str)) sp-normalize)
        (bi "isWellFormed" 0 (quote string) (quote ()) sp-is-well-formed)
        (bi "toWellFormed" 0 (quote string) (quote ()) sp-to-well-formed)
        (bi "slice" 2 (quote string) (quote (int opt-int)) sp-slice)
        (bi "substring" 2 (quote string) (quote (int opt-int)) sp-substring)
        (bi "substr" 2 (quote string) (quote (int opt-int)) sp-substr)
        (bi "concat" 1 (quote string) (quote (rest)) sp-concat)
        (bi "repeat" 1 (quote string) (quote (int)) sp-repeat)
        (bi "padStart" 1 (quote string) (quote (int opt-str)) sp-pad-start)
        (bi "padEnd" 1 (quote string) (quote (int opt-str)) sp-pad-end)
        (bi "trim" 0 (quote string) (quote ()) sp-trim)
        (bi "trimStart" 0 (quote string) (quote ()) sp-trim-start)
        (bi "trimEnd" 0 (quote string) (quote ()) sp-trim-end)
        (bi "toLowerCase" 0 (quote string) (quote ()) sp-lower)
        (bi "toUpperCase" 0 (quote string) (quote ()) sp-upper)
        (bi "toLocaleLowerCase" 0 (quote string) (quote ()) sp-lower)
        (bi "toLocaleUpperCase" 0 (quote string) (quote ()) sp-upper)
        (bi "match" 1 (quote any) (quote (any)) sp-match)
        (bi "matchAll" 1 (quote any) (quote (any)) sp-match-all)
        (bi "search" 1 (quote any) (quote (any)) sp-search)
        (bi "replace" 2 (quote any) (quote (any any)) sp-replace)
        (bi "replaceAll" 2 (quote any) (quote (any any)) sp-replace-all)
        (bi "split" 2 (quote any) (quote (any any)) sp-split)))
(define (sp-static-rows)
  (list (bi "fromCharCode" 1 (quote any) (quote (rest)) sp-from-char-code)
        (bi "fromCodePoint" 1 (quote any) (quote (rest)) sp-from-code-point)
        (bi "raw" 1 (quote any) (quote (obj rest)) sp-raw)))
(define (install-string g)
  (let ((S (ctor g (quote String) 1 STRP sp-construct)))
    (begin (def-builtins STRP (sp-proto-rows))
           (def-builtins S (sp-static-rows))
           (def-data STRP SYM-ITER (native "[Symbol.iterator]" 0 sp-iterate) 5)
           (def-data STRP (quote trimLeft) (js-get STRP (quote trimStart)) 5)
           (def-data STRP (quote trimRight) (js-get STRP (quote trimEnd)) 5)
           S)))
