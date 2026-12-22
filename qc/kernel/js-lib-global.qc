; js-lib-global.qc: the global object's functions and value properties, and Boolean, on js.qc's object model.
; A string is a symbol of UTF-8 bytes (js-lib-string.qc): the URI functions work on bytes, which are the escapes
; themselves, and the parsing functions read code points with char-cp. Lone surrogates have no UTF-8 form here.
; Each family is data: rows (NAME LENGTH RUN) installed by def-rows, the value properties by def-data.

; ---- code sets: tables of byte or code point values, built once ----
(define (code-range a b) (if (< b a) (quote ()) (%cons a (code-range (+ a 1) b))))
(define URI-ALNUM (app (code-range 48 57) (app (code-range 65 90) (code-range 97 122))))
(define URI-MARKS (str-codes "-_.!~*'()" 0))
(define URI-RESERVED (str-codes ";/?:@&=+$,#" 0))
(define URI-UNRESERVED (tbl-set-of (app URI-ALNUM URI-MARKS)))
(define URI-ESCAPE-KEEP (tbl-set-of (app URI-ALNUM (app URI-MARKS URI-RESERVED))))
(define URI-RESERVED-SET (tbl-set-of URI-RESERVED))
(define NO-KEEP (tbl-set-of (quote ())))
(define HEX-UPPER "0123456789ABCDEF")
; WhiteSpace and LineTerminator: TAB VT FF CR LF SP, NBSP, the Zs spaces, LS, PS, ZWNBSP
(define JS-SPACE (tbl-set-of (app (code-range 9 13) (app (list 32 160 5760 8232 8233 8239 8287 12288 65279) (code-range 8192 8202)))))

; ---- code points of UTF-8 text ----
(define (utf8-cont s i n j cp)                     ; the continuation bytes j..n-1 of the character at i, folded into cp
  (if (= j n) cp (utf8-cont s i n (+ j 1) (+ (* cp 64) (%and (%symbyte s (+ i j)) 63)))))
(define (char-cp s i)                              ; the code point of the character whose lead byte is at i
  (let* ((c (%symbyte s i)) (n (sp-char-width c)))
    (if (= n 1) c (utf8-cont s i n 1 (%and c (%shr 255 (+ n 1)))))))
(define (ws-start s i)                             ; the byte index at or after i that is not white space
  (let ((c (%symbyte s i)))
    (if (< c 0) i (if (tbl-has? JS-SPACE (char-cp s i)) (ws-start s (+ i (sp-char-width c))) i))))
(define (upush xs acc) (if (%null? xs) acc (upush (%cdr xs) (%cons (%car xs) acc))))   ; xs in order, onto reversed acc

; ---- encodeURI, decodeURI: accumulators are reversed code lists, tbuild makes the symbol ----
(define (uri-encode s keep) (tbuild (uri-enc-go s keep 0 (quote ()))))
(define (uri-enc-go s keep k acc)
  (let ((c (%symbyte s k)))
    (cond ((< c 0) acc)
          ((tbl-has? keep c) (uri-enc-go s keep (+ k 1) (%cons c acc)))
          (else (uri-enc-go s keep (+ k 1) (upush (list 37 (%symbyte HEX-UPPER (%shr c 4)) (%symbyte HEX-UPPER (%and c 15))) acc))))))
(define (uri-byte-at s p)                          ; the byte of the escape %XX at p, or -1 when there is none
  (if (= (%symbyte s p) 37)
      (let ((h (tdigit (%symbyte s (+ p 1)) 16)) (l (tdigit (%symbyte s (+ p 2)) 16)))
        (if (if (<= 0 h) (<= 0 l) #f) (+ (* h 16) l) -1))
      -1))
(define (uri-lead-len b)                           ; the length of the UTF-8 sequence led by b, 0 when b cannot lead one
  (cond ((= (%and b 224) 192) 2) ((= (%and b 240) 224) 3) ((= (%and b 248) 240) 4) (else 0)))
(define (uri-seq-cp s k n i cp)                    ; the code point of the escapes i..n-1 after the lead at k, or -1
  (if (= i n) cp
      (let ((c (uri-byte-at s (+ k (* 3 i)))))
        (if (if (<= 128 c) (<= c 191) #f) (uri-seq-cp s k n (+ i 1) (+ (* cp 64) (%and c 63))) -1))))
(define (uri-min n) (cond ((= n 2) 128) ((= n 3) 2048) (else 65536)))
(define (uri-cp-ok? cp n)                          ; not overlong, not above U+10FFFF, not a surrogate
  (if (< cp (uri-min n)) #f (if (<= cp 1114111) (not (if (<= 55296 cp) (<= cp 57343) #f)) #f)))
(define (uri-decode s keep) (tbuild (uri-dec-go s keep 0 (quote ()))))
(define (uri-dec-go s keep k acc)
  (let ((c (%symbyte s k)))
    (cond ((< c 0) acc)
          ((= c 37) (uri-dec-esc s keep k acc))
          (else (uri-dec-go s keep (+ k 1) (%cons c acc))))))
(define (uri-dec-esc s keep k acc)                 ; the escape at k: an ASCII byte, or a multi-byte sequence
  (let ((b (uri-byte-at s k)))
    (cond ((< b 0) (throw-error URIERRP (quote malformed-uri)))
          ((< b 128) (uri-dec-go s keep (+ k 3)
                       (if (tbl-has? keep b) (upush (list 37 (%symbyte s (+ k 1)) (%symbyte s (+ k 2))) acc) (%cons b acc))))
          (else (uri-dec-multi s keep k (uri-lead-len b) b acc)))))
(define (uri-dec-multi s keep k n b acc)
  (let ((cp (if (= n 0) -1 (uri-seq-cp s k n 1 (%and b (%shr 255 (+ n 1)))))))
    (if (uri-cp-ok? cp n) (uri-dec-go s keep (+ k (* 3 n)) (sp-utf8 cp acc)) (throw-error URIERRP (quote malformed-uri)))))

; ---- parseInt(string, radix) ----
(define (radix-end s k radix) (if (< (tdigit (%symbyte s k) radix) 0) k (radix-end s (+ k 1) radix)))
(define (radix-value s k end radix acc)            ; the value of the digits in [k, end)
  (if (= k end) acc (radix-value s (+ k 1) end radix (js-add-num (js-mul-num acc radix) (tdigit (%symbyte s k) radix)))))
(define (hex-prefix? s p)                          ; 0x or 0X at p
  (if (= (%symbyte s p) 48) (if (= (%symbyte s (+ p 1)) 120) #t (= (%symbyte s (+ p 1)) 88)) #f))
(define (parse-int s r)
  (let* ((p0 (ws-start s 0)) (c0 (%symbyte s p0)) (neg (= c0 45))
         (p1 (if (if neg #t (= c0 43)) (+ p0 1) p0))
         (rad (if (%null? r) 0 (to-int32 r)))
         (hex (hex-prefix? s p1)) (base (if (= rad 0) (if hex 16 10) rad))
         (p2 (if (if hex (= base 16) #f) (+ p1 2) p1)) (end (radix-end s p2 base)))
    (cond ((if (< base 2) #t (< 36 base)) NOTNUM)
          ((= end p2) NOTNUM)
          (else (let ((v (radix-value s p2 end base 0))) (if neg (js-neg v) v))))))

; ---- parseFloat(string): the longest StrDecimalLiteral prefix, after white space ----
(define (digits-end s p) (if (num-digit? (%symbyte s p)) (digits-end s (+ p 1)) p))
(define (exp-tail s p)                             ; the end of an exponent at p: p itself when absent or digitless
  (if (if (= (%symbyte s p) 101) #t (= (%symbyte s p) 69))
      (let* ((q (if (num-sign? (%symbyte s (+ p 1))) (+ p 2) (+ p 1))) (r (digits-end s q)))
        (if (= r q) p r))
      p))
(define (decimal-end s p)                          ; the end of the unsigned decimal numeral at p, -1 without digits
  (let* ((p1 (digits-end s p)) (dot (= (%symbyte s p1) 46)) (p2 (if dot (digits-end s (+ p1 1)) p1)))
    (if (if (< p p1) #t (< (+ p1 1) p2)) (exp-tail s p2) -1)))
(define (parse-float-text s)
  (let* ((p0 (ws-start s 0)) (sg (%symbyte s p0)) (p1 (if (num-sign? sg) (+ p0 1) p0)) (e (decimal-end s p1)))
    (cond ((str-at? s "Infinity" p1 0) (if (= sg 45) NINF POSINF))
          ((< e 0) NOTNUM)
          (else (let ((f (%sym2f (tpiece s p0 e)))) (if (%null? f) NOTNUM (num-norm-mul f)))))))

; ---- isFinite on a number ----
(define (finite-value? n) (if (int? n) #t (if (nan? n) #f (not (finf? n)))))

; ---- the global functions, rows (NAME LENGTH RUN) ----
(define (global-rows)
  (list (list (quote encodeURI) 1 (fn (this args nt) (uri-encode (to-string (arg args 0)) URI-ESCAPE-KEEP)))
        (list (quote encodeURIComponent) 1 (fn (this args nt) (uri-encode (to-string (arg args 0)) URI-UNRESERVED)))
        (list (quote decodeURI) 1 (fn (this args nt) (uri-decode (to-string (arg args 0)) URI-RESERVED-SET)))
        (list (quote decodeURIComponent) 1 (fn (this args nt) (uri-decode (to-string (arg args 0)) NO-KEEP)))
        (list (quote parseInt) 2 (fn (this args nt) (parse-int (to-string (arg args 0)) (arg args 1))))
        (list (quote parseFloat) 1 (fn (this args nt) (parse-float-text (to-string (arg args 0)))))
        (list (quote isNaN) 1 (fn (this args nt) (bool (nan? (to-number (arg args 0))))))
        (list (quote isFinite) 1 (fn (this args nt) (bool (finite-value? (to-number (arg args 0))))))))

; ---- Boolean: the constructor, and the prototype's rows ----
(define (boolean-ctor this args nt)
  (let ((b (bool (truthy? (arg args 0)))))
    (if (%null? nt) b (let ((o (wrap-prim b))) (begin (%store o 1 (proto-from nt BOOLP)) o)))))
(define (boolean-proto-rows)
  (list (list (quote toString) 0 (fn (this args nt) (if (this-bool this) (quote true) (quote false))))
        (list (quote valueOf) 0 (fn (this args nt) (this-bool this)))))

(define (install-global g)
  (begin
    (def-data g (quote globalThis) g 5)
    (def-data g (quote NaN) NOTNUM 0) (def-data g (quote Infinity) POSINF 0) (def-data g (quote undefined) (quote ()) 0)
    (def-rows g (global-rows))
    (ctor g (quote Boolean) 1 BOOLP boolean-ctor)
    (def-rows BOOLP (boolean-proto-rows))
    g))
