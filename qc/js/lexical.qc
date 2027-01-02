;; The non-ASCII Space_Separator characters and the BOM.
(rare (js-space-size)
  (let (a (peek 0) b (peek 1) c (peek 2))
    (if (and (= a 0xc2) (= b 0xa0)) 2
      (case (| (<< a 16) (<< b 8) c)
        (0xe19a80 0xe280af 0xe2819f 0xe38080 0xefbbbf) 3
        (if (and (= a 0xe2) (= b 0x80) (u< (- c 0x80) 11)) 3 0)))))
(def (js-space-passed?) (and (>= (peek 0) 128) (let (n (js-space-size)) (do (skip n) n))))
(def (js-hashbang p n)
  (if (and (>= n 2) (= (load1 p 0) '#') (= (load1 p 1) '!')) (- (line-end (+ p 2) (+ p n)) p) 0))

;; A legacy octal escape has at most three digits and denotes one byte's
;; worth of code points. 8 and 9 stand for themselves outside strict mode.
(rare (js-digit-escape)
  (let (c (peek 0))
    (if (and (load8 JS-STRICT 0) (or (!= c '0') (digit? (peek 1)))) (no-escape)
      (>= c '8') (do (skip 1) c)
      (digit-escape 8))))

(use "js/letters.qc")

;; A TOKEN IS READ ONCE. The look ahead passes all of a text before it is translated, and what it saw stands here in turn, in one word each: where the token before
;; ended (28 bits), how many bytes lie between (8), its length (5), how many lines end between (2), whether it is a name (1), and its number or the name's entry (20).
;; What doesn't fit there or has a value of its own stands there as 0, and is read anew. A text in quotes that hides nothing is a name of no length, with its own
;; as what it is.
(def TOKENS TURNS-3) (def TOKENS-SIZE (<< 1 27))
(def READ-TEXT 0) (def READ-NEXT 8) (def READ-END 16) (def READ-PASSED 24)   ; where the text lies, the token that comes next, the end, and what was passed of the text
(room TOKENS-AT 32)
(def READ-FROM 0xfffffff)
(def (tokens-from p) (do (store8 TOKENS-AT READ-TEXT p) (store8 TOKENS-AT READ-NEXT 0) (store8 TOKENS-AT READ-END 0) (store8 TOKENS-AT READ-PASSED 0) (store8 TOKENS 0 -1)))
(def (tokens-away) (if (> (load8 TOKENS-AT READ-END) PAGE) (turn-away TOKENS (pages (load8 TOKENS-AT READ-END)))))
(def (token-again)
  (let (at (- (g POS) (load8 TOKENS-AT READ-TEXT)) n (load8 TOKENS-AT READ-NEXT) w (load8 (+ TOKENS n) 0))
    (if (not (u< at (load8 TOKENS-AT READ-PASSED))) (token-noted at)
      (!= (& w READ-FROM) at) (token-sought at)
      (token-stands n w))))
(def (token-stands n w)
  (let (what (>>> w 44))
    (store8 TOKENS-AT READ-NEXT (+ n 8))
    (if (not what) (token-read)
      (let (start (+ (g POS) (& (>> w 28) 255)) lines (& (>> w 41) 3))
        (s START start) (s POS (+ start (& (>> w 36) 31))) (s LINE (+ (g LINE) lines)) (s LAST-LINE lines)
        (if (not (& (>> w 43) 1)) (s TOK what)
          (& (>> w 36) 31) (is-token '<name>' (entry-name what))
          (do (s POS (+ start what 2)) (is-token '<string>' (identifier (+ start 1) what 1 (g END)))))))))
(closed (token-noted at)
  (let (line (g LINE) n (load8 TOKENS-AT READ-END))
    (s NAME-ENTRY 0)
    (token-read)
    (let (k (g TOK) start (- (g START) (load8 TOKENS-AT READ-TEXT)) space (- start at) end (- (g POS) (load8 TOKENS-AT READ-TEXT)) lines (- (g LINE) line)
          valued (& (js-does k) HAS-VALUE) text (and valued (= k '<string>') (g NAME-ENTRY)) size (if text 0 (- end start))
          what (if (not valued) k text (- end start 2) (g NAME-ENTRY)))
      (if (and (u< at READ-FROM) (< n (- TOKENS-SIZE 16)))
        (do (store8 (+ TOKENS n) 0 (| at (if (and (u< space 256) (u< size 32) (u< lines 4) (< what (<< 1 20))) (| (<< space 28) (<< size 36) (<< lines 41) (<< (!= valued 0) 43) (<< what 44)) 0)))
            (store8 (+ TOKENS n) 8 -1)
            (store8 TOKENS-AT READ-END (+ n 8)) (store8 TOKENS-AT READ-NEXT (+ n 8)) (store8 TOKENS-AT READ-PASSED end))))))
;; Who went to another place: the last token that doesn't begin behind it. At its first letter only what lies in front of it is missing.
(closed (token-sought at)
  (let (i (rec go (low 0 high (>> (load8 TOKENS-AT READ-END) 3))
            (if (<= (- high low) 1) low
              (let (mid (>> (+ low high) 1)) (if (<= (& (load8 (nth TOKENS mid) 0) READ-FROM) at) (go mid high) (go low mid)))))
        w (load8 (nth TOKENS i) 0))
    (if (= (& w READ-FROM) at) (token-stands (* 8 i) w)
      (do (store8 TOKENS-AT READ-NEXT (* 8 (+ i 1))) (token-read)))))
(def (js-id-start? c) (if (u< c 128) (starts c NAME) (& (>> (letter-says c) SAYS-ID-START) 1)))
(def (js-id-part? c) (if (u< c 128) (!= (starts c (| NAME NUMBER)) 0) (or (& (>> (letter-says c) SAYS-ID-ON) 1) (= (| c 1) 0x200d))))
(def (js-id-extra? c) (or (= c 92) (>= c 128)))
(def (js-next-code) (utf8-code (g POS) (- (g END) (g POS)) 0))
(def (js-wide-name? part)
  (let (c (peek 0)) (or (= c 92) (and (>= c 128) (let (cp (>> (js-next-code) 3)) (if part (js-id-part? cp) (js-id-start? cp)))))))
(rare (js-keyword-name) val
  (let (p (g START) end (g POS))
    (if (and (< p end) (starts (load1 p 0) NAME))
      (let (x (identifier p (- end p) 1 end)) (do (next) x))
      (do (unexpected) (val 0)))))
;; Only a non-ASCII scalar or backslash leaves the common name scan.
;; The prefix is ASCII. Escapes never occupy more bytes decoded than written.
(rare (js-wide-name)
  (let (buf (decode-room) n (- (g POS) (g START)))
    (copy buf (g START) n)
    (rec go (n n)
      (let (c (peek 0) slash (= c 92)
            code (if slash (do (if (!= (peek 1) 'u') (no-escape)) (skip 2) (<< (int (js:unicode)) 3))
                      (< c 128) (+ (<< c 3) 1) (js-next-code))
            cp (>> code 3))
        (if (if n (js-id-part? cp) (js-id-start? cp))
          (do (skip (& code 7)) (go (+ n (utf8 (+ buf n) cp))))
          (or slash (= n 0) (< code 0)) (syntax "invalid identifier")
          (let (x (identifier buf n 0 (+ buf n)))
            (if (small? x) (is-token '<reserved>' (identifier buf n 1 (+ buf n))) (is-token (if (js-receiver-name? x) '<reserved>' '<name>') x))))))))

;; A receiver may occur in expressions but cannot be bound. In strict
;; code eight more names are reserved, and eval and arguments cannot be bound.
(def (js-receiver-name? (x val)) (and (= (str-len x) 4) (name-is? x "this")))
(rare (js-strict-word? (x val))
  (case (str-len x)
    5 (name-is? x "yield")
    6 (or (name-is? x "public") (name-is? x "static"))
    7 (or (name-is? x "package") (name-is? x "private"))
    9 (or (name-is? x "interface") (name-is? x "protected"))
    10 (name-is? x "implements")
    0))
(def (js-strict-binding? (x val)) (or (js-strict-word? x) (name-is? x "eval") (name-is? x "arguments")))
;; `#x` is no text that a program can make: its field has a name of the library, which nobody else finds.
(def (js-private-name? (x val)) (= (str-byte x 0) 35))
(def (member-name (x val)) val (if (js-private-name? x) (named (marked-text x)) x))
(def (private-here?) (and (comes? '<name>') (js-private-name? (token)) (not (load8 OWN-TEXT 0))))
(def (js-private-seen (x val)) (if (comes? 'in') (literal (member-name x)) (unexpected)))
(def (js-forbidden? (x val) how binding)
  (or (js-private-name? x) (later-word x how) (and (load8 JS-STRICT 0) (if binding (js-strict-binding? x) (js-strict-word? x)))))
(def (js-binding-name (x val) how)
  (if (or (not x) (js-receiver-name? x) (js-forbidden? x how 1)) (unexpected)))
(def (js-check-binding) (js-binding-name (name-seen) (later-around)))
