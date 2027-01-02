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

;; Each boundary packs the first scalar of a run above two membership bits.
(use "js/identifiers.qc")
(room JS-ID-RANGES (* 4 JS-ID-COUNT) js-id-fill)
(def (js-id-fill to) (term-words to (JS-ID-TERMS)))
(def (js-id-range i) (load4 (+ JS-ID-RANGES (<< i 2)) 0))
(rare (js-id-kind cp)
  (rec go (lo 0 hi JS-ID-COUNT)
    (if (= (+ lo 1) hi) (& (js-id-range lo) 3)
      (let (m (>> (+ lo hi) 1))
        (if (u< cp (>> (js-id-range m) 2)) (go lo m) (go m hi))))))
(def (js-id-start? c) (if (u< c 128) (starts c NAME) (>> (js-id-kind c) 1)))
(def (js-id-part? c) (if (u< c 128) (!= (starts c (| NAME NUMBER)) 0) (& (js-id-kind c) 1)))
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
(def (js-receiver-name? (x val)) (and (= (str-len x) 4) (= x (name-of "this"))))
(rare (js-strict-word? (x val))
  (case (str-len x)
    5 (= x (name-of "yield"))
    6 (or (= x (name-of "public")) (= x (name-of "static")))
    7 (or (= x (name-of "package")) (= x (name-of "private")))
    9 (or (= x (name-of "interface")) (= x (name-of "protected")))
    10 (= x (name-of "implements"))
    0))
(def (js-strict-binding? (x val)) (or (js-strict-word? x) (= x (name-of "eval")) (= x (name-of "arguments"))))
(def (js-check-binding)
  (if (and (comes? '<name>') (or (js-receiver-name? (token)) (and (load8 JS-STRICT 0) (js-strict-binding? (token)))))
    (unexpected)))

;; tmpl-go in syntax/js-lex.qc. POS is just after the opening backtick
;; or the closing brace of the previous substitution. Only cooked text
;; is needed for untagged literals.
(rare (js-piece)
  (let (room (decode-room))
    (rec go (n 0)
      (let (c (peek 0) at (+ room n))
        (if (>= (g POS) (g END)) (syntax "unfinished template")
            (or (= c 96) (and (= c '$') (= (peek 1) '{')))
              (do (skip (if (= c 96) 1 2)) (if (not (load8 PASSES 0)) (string-token room n)) (!= c 96))
            (= c 92) (do (skip 1)
              (if (and (digit? (peek 0)) (or (!= (peek 0) '0') (digit? (peek 1)))) (no-escape))
              (go (+ n (decode-one at))))
            (eol? c) (do (newline) (store1 at 0 10) (go (+ n 1)))
            (do (store1 at 0 c) (skip 1) (go (+ n 1))))))))
