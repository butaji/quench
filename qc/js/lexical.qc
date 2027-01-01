;; UTF-8 encodings of LINE SEPARATOR and PARAGRAPH SEPARATOR. Both are
;; allowed in string literals but terminate comments and regular expressions.
(def (js-separator? p end)
  (and (< p end) (= (load1 p 0) 0xe2) (<= (+ p 3) end) (= (load1 p 1) 0x80) (u< (- (load1 p 2) 0xa8) 2)))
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
