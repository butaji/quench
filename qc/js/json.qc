;; JSON. Reading: each part gives its value and leaves the place behind it in JSON-AT. Writing: into one text that grows (lua/lib.qc).
(room JSON-AT 8)
(def (json-byte (s val) p) (if (u< p (str-len s)) (str-byte s p) 0))
(def (json-end p (v val)) val (do (store8 JSON-AT 0 p) v))
(def (json-past (s val) p) (rec go (p p) (if (case (json-byte s p) (32 10 13 9) 1 0) (go (+ p 1)) p)))
(def (json-next (s val)) (json-past s (load8 JSON-AT 0)))
(rare (json-fails (text val)) val (thrown (js-error-object (loadv ROOTS R-SYNTAX-PROTO) text)))
(rare (json-wrong (s val) p text) val
  (let (line (rec go (i 0 n 1) (if (< i p) (go (+ i 1) (+ n (= (str-byte s i) 10))) n))
        from (rec go (i p) (if (and (> i 0) (!= (str-byte s (- i 1)) 10)) (go (- i 1)) i))
        out (append-all (append-all (append-all (text-buffer) (str-text text)) (str-text " JSON at position ")) (int-text p))
        out (append-all (append-all (append-all out (str-text " (line ")) (int-text line)) (str-text " column ")))
    (json-fails (text-done (append-byte (append-all out (int-text (+ (- p from) 1))) ')')))))
;; What stands at p can't stand there; WHY, if it is no 0, says what should.
(rare (json-unexpected (s val) p why) val
  (let (n (str-len s) c (json-byte s p) a (max 0 (- p 10)) z (min n (+ p 10)))
    (if why (json-wrong s p why)
      (>= p n) (json-fails (str-text "Unexpected end of JSON input"))
      (= c '"') (json-wrong s p "Unexpected string in")
      (or (= c '-') (digit? c)) (json-wrong s p "Unexpected number in")
      (let (w (utf8-at s p 1) out (append-all (text-buffer) (str-text "Unexpected token '")) out (append-all (append-read out s p (if (< w 0) 1 (& w 7))) (str-text "', "))
            all (<= n 40) out (append-byte (if (or all (= a 0)) out (append-all out (str-text "..."))) '"')
            out (append-byte (if all (append-read out s 0 n) (append-read out s a (- z a))) '"') out (if (or all (= z n)) out (append-all out (str-text "..."))))
        (json-fails (text-done (append-all out (str-text " is not valid JSON"))))))))
(closed (json-value (s val) p) val
  (let (p (json-past s p) c (json-byte s p))
    (case c
      '"' (json-string s (+ p 1))
      '{' (json-object s (+ p 1))
      '[' (json-array s (+ p 1))
      't' (json-word s p "true" TRUE)
      'f' (json-word s p "false" FALSE)
      'n' (json-word s p "null" JS-NULL)
      (if (or (= c '-') (digit? c)) (json-number s p) (json-unexpected s p 0)))))
(def (json-word (s val) p word (v val)) val
  (rec go (i 0) (if (= i (load8 word 0)) (json-end (+ p i) v) (= (json-byte s (+ p i)) (load1 (+ word i) 8)) (go (+ i 1)) (json-unexpected s (+ p i) 0))))
(def (json-digits (s val) p why) (if (digit? (json-byte s p)) (rec go (p p) (if (digit? (json-byte s p)) (go (+ p 1)) p)) (do (json-unexpected s p why) p)))
(closed (json-number (s val) p) val
  (let (a (+ p (= (json-byte s p) '-')) b (if (= (json-byte s a) '0') (+ a 1) (json-digits s a "No number after minus sign in")))
    (if (digit? (json-byte s b)) (json-unexpected s b 0))
    (let (c (if (= (json-byte s b) '.') (json-digits s (+ b 1) "Unterminated fractional number in") b)
          d (if (= (| (json-byte s c) 32) 'e') (let (q (+ c 1) q (+ q (case (json-byte s q) ('+' '-') 1 0))) (json-digits s q "Exponent part is missing a number in")) c)
          at (+ (int s) BYTES))
      (json-end d (if (and (= d b) (= a p) (< (- d p) 15)) (int-val (rec go (i p n 0) (if (< i d) (go (+ i 1) (+ (* n 10) (- (str-byte s i) '0'))) n))) (let (v (number-in (+ at p) (+ at d))) (if (and (!= a p) (= v (int-word 0))) (num-val (num LOWEST)) v)))))))
;; The first byte from p on that doesn't stand for itself.
(def (json-plain (s val) p) (rec go (p p) (let (c (json-byte s p)) (if (or (u< c 32) (= c '"') (= c 92)) p (go (+ p 1))))))
(closed (json-string (s val) p) val
  (let (q (json-plain s p)) (if (= (json-byte s q) '"') (json-end (+ q 1) (utf8-part s p (- q p))) (json-mixed s p q))))
(closed (json-mixed (s val) p q) val
  (rec go (out (text-buffer) p p q q)
    (let (out (append-read out s p (- q p)) c (json-byte s q))
      (if (= c '"') (json-end (+ q 1) (text-done out))
        (!= c 92) (json-wrong s q (if (< q (str-len s)) "Bad control character in string literal in" "Unterminated string in"))
        (let (c (json-byte s (+ q 1)) b (case c ('"' 92 '/') c 'n' 10 't' 9 'r' 13 'b' 8 'f' 12 0))
          (if (and (= b 0) (!= c 'u')) (json-unexpected s (+ q 1) "Bad escaped character in")
            b (let (p (+ q 2) out (append-byte out b)) (go out p (json-plain s p)))
            (let (c (json-unit s (+ q 2)) pair (and (= (& c 0xfc00) 0xd800) (= (json-byte s (+ q 6)) 92) (= (json-byte s (+ q 7)) 'u')) low (if pair (json-unit s (+ q 8)) 0)
                  pair (= (& low 0xfc00) 0xdc00) p (+ q 6 (if pair 6 0)) out (append-utf8 out (if pair (+ 0x10000 (<< (& c 1023) 10) (& low 1023)) c)))
              (go out p (json-plain s p)))))))))
(closed (json-unit (s val) p)
  (rec go (i 0 n 0) (if (= i 4) n (let (c (json-byte s (+ p i)) d (if (digit? c) (- c '0') (let (d (- (| c 32) 'a')) (if (u< d 6) (+ d 10) -1)))) (if (< d 0) (do (json-unexpected s (+ p i) "Bad Unicode escape in") 0) (go (+ i 1) (+ (* n 16) d)))))))
(closed (json-array (s val) p) val
  (let (a (js-empty) p (json-past s p))
    (if (= (json-byte s p) ']') (json-end (+ p 1) a)
      (rec go (p p)
        (do (js-push-any a (json-value s p))
            (let (q (json-next s)) (case (json-byte s q) ',' (go (+ q 1)) ']' (json-end (+ q 1) a) (json-unexpected s q "Expected ',' or ']' after array element in"))))))))
(closed (json-object (s val) p) val
  (let (o (js-instance (loadv ROOTS R-OBJECT-PROTO) (val 0)) p (json-past s p))
    (if (= (json-byte s p) '}') (json-end (+ p 1) o)
      (rec go (p p why "Expected property name or '}' in")
        (let (k (if (= (json-byte s p) '"') (js-key (json-name s (+ p 1))) (json-unexpected s p why)) q (json-next s))
          (if (!= (json-byte s q) ':') (json-unexpected s q "Expected ':' after property name in"))
          (raw-set o k (json-value s (+ q 1)))
          (let (q (json-next s))
            (case (json-byte s q) ',' (go (json-past s (+ q 1)) "Expected double-quoted property name in") '}' (json-end (+ q 1) o) (json-unexpected s q "Expected ',' or '}' after property value in"))))))))
;; A name that is known already makes no new text.
(def (json-name (s val) p) val
  (let (q (json-plain s p) at (+ (int s) BYTES)) (if (= (json-byte s q) '"') (json-end (+ q 1) (identifier (+ at p) (- q p) 1 (+ at (align8 (str-len s))))) (named (json-mixed s p q)))))
;; What a value that is no text turned into.
(rare (json-other (s val)) val
  (if (or (str-same s (str-text "undefined")) (str-same s (str-text "[object Object]"))) (json-fails (text-done (append-all (append-byte (append-all (append-byte (text-buffer) '"') s) '"') (str-text " is not valid JSON")))) (json-value s 0)))
(closed (js-json (f val) (self val) (x val)) val
  (let (s (bytes-written (js-text x 0) 1) v (if (or (= x 0) (js-object? x)) (json-other s) (json-value s 0)) p (json-next s))
    (if (< p (str-len s)) (json-unexpected s p "Unexpected non-whitespace character after") v)))

;; What each part of a value needs to know: who replaces values, which keys count, what a step to the right is, and which objects we are in.
(def J-FOR 0) (def J-KEYS 1) (def J-GAP 2) (def J-IN 3)
;; What stands for v under the key k of o.
(closed (json-stand (w val) (o val) (k val) (v val)) val
  (let (v (if (js-object? v) (let (m (js-read v (name-of "toJSON"))) (if (function-object? m) (lua-first (lua-call-2 m v (js-text k 0))) (let (own (js-unboxed v)) (if own own v)))) v) f (stay-at w J-FOR))
    (if f (lua-first (lua-call-3 f o (js-text k 0) v)) v)))
(def (json-silent? (v val)) (or (= v 0) (function-object? v)))
(closed (json-quote (out val) (s val)) val
  (if (wide? s) (json-quote-wide out s)
    (rec go (out (append-byte out '"') p 0)
      (let (q (json-plain s p) out (append-text out s p (- q p)))
        (if (>= q (str-len s)) (append-byte out '"') (go (json-escape out (json-byte s q)) (+ q 1)))))))
(closed (json-escape (out val) c) val
  (let (e (case c (34 92) c 10 'n' 9 't' 13 'r' 8 'b' 12 'f' 0) out (append-byte out 92))
    (if e (append-byte out e) (rec go (k 12 out (append-byte out 'u')) (if (< k 0) out (let (d (& (>> c k) 15)) (go (- k 4) (append-byte out (+ d (if (< d 10) '0' 87))))))))))
;; Half of a pair is written by its number.
(closed (json-quote-wide (out val) (s val)) val
  (rec go (out (append-byte out '"') i 0)
    (if (= i (units s)) (append-byte out '"')
      (let (c (code-at s i) n (+ 1 (two-units? c))) (go (if (or (u< c 32) (= c '"') (= c 92) (u< (- c 0xd800) 0x800)) (json-escape out c) (append-text out s i n)) (+ i n))))))
(closed (json-line (out val) (gap val) deep) val
  (if (= (str-len gap) 0) out (rec go (i 0 out (append-byte out 10)) (if (< i deep) (go (+ i 1) (append-all out gap)) out))))
(closed (json-write (out val) (w val) (v val) deep) val
  (if (str? v) (json-quote out (flat v))
    (number? v) (append-all out (if (and (float? v) (odd-num (num-of v))) (str-text "null") (js-text v 0)))
    (big? v) (js-type-fails "Do not know how to serialize a BigInt")
    (not (js-object? v)) (append-all out (js-text v 0))
    (let (in (stay-at w J-IN) gap (stay-at w J-GAP) array (js-array-like? v) end (if array ']' '}'))
      (rec go (i 0) (if (< i deep) (if (= (js-at in i) v) (thrown (js-error-object (loadv ROOTS R-TYPE-ERROR-PROTO) (str-text "Converting circular structure to JSON"))) (go (+ i 1)))))
      (js-put in deep v)
      (let (out (if array (json-items (append-byte out '[') w v (+ deep 1)) (json-fields (append-byte out '{') w v (+ deep 1))) some (< (load8 JSON-AT 0) 0))
        (append-byte (if some (json-line out gap deep) out) end)))))
;; Both leave in JSON-AT whether they wrote anything: -1, else 0.
(def (json-part (out val) (w val) deep some) val (json-line (if some (append-byte out ',') out) (stay-at w J-GAP) deep))
(closed (json-items (out val) (w val) (v val) deep) val
  (let (proxy (js-proxy? v) n (if proxy (js-integer (js-told v (lua-index v (js-length)))) (js-size v))) (rec go (i 0 out out)
    (if (>= i n) (json-end (- 0 (> i 0)) out)
      (let (x (json-stand w v (int-word i) (js-told v (if proxy (js-read v (int-word i)) (js-at v i)))) out (json-part out w deep i)) (go (+ i 1) (json-write out w (if (json-silent? x) JS-NULL x) deep)))))))
(closed (json-fields (out val) (w val) (v val) deep) val
  (let (keys (stay-at w J-KEYS) keys (if keys keys (js-keys v v v (int-word 0))) n (js-size keys))
    (rec go (i 0 some 0 out out)
      (if (= i n) (json-end (- 0 some) out)
        (let (k (js-at keys i) x (json-stand w v k (js-told v (lua-index v (js-key k)))))
          (if (json-silent? x) (go (+ i 1) some out)
            (let (out (json-quote (json-part out w deep some) k) out (append-byte out ':') out (if (str-len (stay-at w J-GAP)) (append-byte out 32) out)) (go (+ i 1) 1 (json-write out w x deep)))))))))
(closed (js-json-text (f val) (self val) (o val) (by val) (keys val) (gap val)) val
  (let (w (stay-4 by keys gap (js-empty)) v (json-stand w o (empty-str) (lua-index o (empty-str)))) (if (json-silent? v) (val 0) (text-done (json-write (text-buffer) w v 0)))))

;; A LARGE LITERAL THAT IS JSON is read as such when its value is asked for: it makes no rows. What the text says is looked through once to know that.
(def JSON-LARGE (<< 1 16))
(room JSON-NOT 16)   ; the last one that was too short: where it begins and ends. None in it is longer.
(def (skim-past p) (rec go (p p) (if (case (load1 p 0) (32 10 13 9) 1 0) (go (+ p 1)) p)))
(def (skim-digits p) (if (digit? (load1 p 0)) (rec go (p p) (if (digit? (load1 p 0)) (go (+ p 1)) p)) 0))
(closed (skim-number p)
  (let (p (+ p (= (load1 p 0) '-')) p (if (= (load1 p 0) '0') (+ p 1) (skim-digits p)) p (if (and p (= (load1 p 0) '.')) (skim-digits (+ p 1)) p))
    (if (and p (= (| (load1 p 0) 32) 'e')) (let (c (load1 p 1)) (skim-digits (+ p 1 (or (= c '+') (= c '-'))))) (and p (starts (load1 p 0) NUMBER)) 0 p)))
;; Of a text only what both languages take the same way, and no `__proto__`. Each gives the place behind, or 0.
(closed (skim-text p)
  (if (= (load2 p 1) 0x5f5f) 0
    (rec go (p (+ p 1))
      (let (c (load1 p 0))
        (if (= c '"') (+ p 1) (u< c 32) 0 (!= c 92) (go (+ p 1)) (case (load1 p 1) ('"' 92 '/' 'n' 't' 'r' 'b' 'f') 1 0) (go (+ p 2)) 0)))))
(def (skim-word p word) (rec go (i 0) (if (= i (load8 word 0)) (+ p i) (= (load1 (+ p i) 0) (load1 (+ word i) 8)) (go (+ i 1)) 0)))
(closed (skim-value p)
  (case (load1 p 0)
    '"' (skim-text p) 't' (skim-word p "true") 'f' (skim-word p "false") 'n' (skim-word p "null")
    ('[' '{')
      (let (fields (= (load1 p 0) '{') end (+ (load1 p 0) 2) p (skim-past (+ p 1)))
        (if (= (load1 p 0) end) (+ p 1)
          (rec go (p p)
            (let (q (if (not fields) p (!= (load1 p 0) '"') 0 (let (q (skim-text p) q (if q (skim-past q) q)) (if (and q (= (load1 q 0) ':')) (skim-past (+ q 1)) 0))) q (if q (skim-value q) q) q (if q (skim-past q) q))
              (if (= q 0) q (= (load1 q 0) ',') (go (skim-past (+ q 1))) (= (load1 q 0) end) (+ q 1) 0)))))
    (skim-number p)))
(def (json-here?)
  (let (p (g START))
    (if (or (not (or (comes? '[') (comes? '{'))) (< (- (g END) p) JSON-LARGE) (u< (- p (load8 JSON-NOT 0)) (- (load8 JSON-NOT 8) (load8 JSON-NOT 0)))) 0
      (let (q (skim-value p)) (if (< (- q p) JSON-LARGE) (do (if q (do (store8 JSON-NOT 0 p) (store8 JSON-NOT 8 q))) 0) q)))))
(closed (json-literal)
  (let (p (g START) q (skim-value p))
    (s LINE (+ (g LINE) (rec go (i p n 0) (if (< i q) (go (+ i 1) (+ n (= (load1 i 0) 10))) n)))) (s POS q) (next)
    (literal (str-of p (- q p))) (seen X-VALUE (helped js-json-known (one-value) -1 -1) 0)))
(def (js-json-known (f val) (s val)) val (json-value s 0))
