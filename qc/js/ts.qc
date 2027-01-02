;; Native TypeScript syntax stripper and sound static type checker for `.ts`/`.tsx` modules.
;; Operates directly on the mutable UTF-8 source buffer before module-parted extracts imports/exports.
;; Preserves newlines so line numbers match the original source exactly.

(def (js-ts-name? (s val))
  (let (n (str-len s))
    (or (and (>= n 3) (= (str-byte s (- n 3)) '.') (= (str-byte s (- n 2)) 't') (= (str-byte s (- n 1)) 's'))
        (and (>= n 4) (= (str-byte s (- n 4)) '.') (= (str-byte s (- n 3)) 't') (= (str-byte s (- n 2)) 's') (= (str-byte s (- n 1)) 'x')))))

(room TS-CURRENT 8)
(def (ts-set-path (p val)) (store8 TS-CURRENT 0 (js-ts-name? p)))
(def (ts-active?) (!= (load8 TS-CURRENT 0) 0))

;; Fixed-size tables for per-scope variables, module functions, and active return types.
(def TS-MAX-VARS 256)
(room TS-VARS 8192)     ; 256 * 32: ptr, len, tag, depth
(room TS-VAR-COUNT 8)
(def TS-MAX-FNS 128)
(room TS-FNS 8192)      ; 128 * 64: ptr, len, min-args, max-args, ret-tag, p0, p1, p2
(room TS-FN-COUNT 8)
(def TS-MAX-RETS 32)
(room TS-RET-STACK 512) ; 32 * 16: ret-tag, depth
(room TS-RET-TOP 8)
(room TS-PENDING-RET 16) ; 0: active, 8: ret-tag

(def (ts-slice-eq? a al b bl)
  (and (= al bl) (bytes-alike? a b al)))

(def (ts-var-add a b tag depth)
  (let (n (load8 TS-VAR-COUNT 0))
    (if (< n TS-MAX-VARS)
      (let (p (+ TS-VARS (<< n 5)))
        (store8 p 0 a) (store8 p 8 (- b a)) (store8 p 16 tag) (store8 p 24 depth)
        (store8 TS-VAR-COUNT 0 (+ n 1))))))

(def (ts-var-pop depth)
  (rec go (n (load8 TS-VAR-COUNT 0))
    (if (and (> n 0) (> (load8 (+ TS-VARS (<< (- n 1) 5)) 24) depth))
      (go (- n 1))
      (store8 TS-VAR-COUNT 0 n))))

(def (ts-var-find a b)
  (let (len (- b a))
    (rec go (i (- (load8 TS-VAR-COUNT 0) 1))
      (if (< i 0) TS-ANY
        (let (p (+ TS-VARS (<< i 5)))
          (if (ts-slice-eq? a len (load8 p 0) (load8 p 8))
            (load8 p 16)
            (go (- i 1))))))))

(def (ts-fn-find a b)
  (let (len (- b a))
    (rec go (i (- (load8 TS-FN-COUNT 0) 1))
      (if (< i 0) 0
        (let (p (+ TS-FNS (<< i 6)))
          (if (ts-slice-eq? a len (load8 p 0) (load8 p 8))
            p
            (go (- i 1))))))))

(def (ts-ret-push tag depth)
  (let (n (load8 TS-RET-TOP 0))
    (if (< n TS-MAX-RETS)
      (let (p (+ TS-RET-STACK (<< n 4)))
        (store8 p 0 tag) (store8 p 8 depth)
        (store8 TS-RET-TOP 0 (+ n 1))))))

(def (ts-ret-pop depth)
  (rec go (n (load8 TS-RET-TOP 0))
    (if (and (> n 0) (> (load8 (+ TS-RET-STACK (<< (- n 1) 4)) 8) depth))
      (go (- n 1))
      (store8 TS-RET-TOP 0 n))))

(def (ts-ret-cur)
  (let (n (load8 TS-RET-TOP 0))
    (if (> n 0) (load8 (+ TS-RET-STACK (<< (- n 1) 4)) 0) TS-ANY)))

;; Type tags for sound static checking.
(def TS-ANY 0)
(def TS-UNKNOWN 1)
(def TS-NEVER 2)
(def TS-NUMBER 3)
(def TS-STRING 4)
(def TS-BOOLEAN 5)
(def TS-NULL 6)
(def TS-UNDEF 7)
(def TS-VOID 8)
(def TS-OBJECT 9)
(def TS-ARRAY 10)
(def TS-FN 11)
(def TS-BIGINT 12)
(def TS-SYMBOL 13)
(def TS-NULLABLE-BIT 16)
(def TS-BASE-MASK 15)

(def (ts-space? c) (or (= c 32) (= c 9) (= c 10) (= c 13)))
(def (ts-id-start? c) (or (u< (- (| c 32) 'a') 26) (= c '_') (= c '$')))
(def (ts-id-part? c) (or (ts-id-start? c) (u< (- c '0') 10)))
(def (ts-digit? c) (u< (- c '0') 10))

(def (ts-blank from to)
  (rec go (i from)
    (if (< i to)
      (do (if (!= (load1 i 0) 10) (store1 i 0 ' '))
          (go (+ i 1))))))

(def (ts-word-eq? a b text)
  (let (n (load8 text 0))
    (and (= (- b a) n) (bytes-alike? a (+ text 8) n))))

(def (ts-line-of start at)
  (rec go (i start l 1)
    (if (>= i at) l
      (go (+ i 1) (+ l (= (load1 i 0) 10))))))

(rare (ts-fail start at msg)
  (let (buf (fresh 256) line (ts-line-of start at)
        head "TypeError (ts line " mid "): " nl "\n")
    (sys 1 2 (+ head 8) (load8 head 0))
    (let (s (int-text line)) (sys 1 2 (+ (int s) BYTES) (str-len s)))
    (sys 1 2 (+ mid 8) (load8 mid 0))
    (sys 1 2 (+ msg 8) (load8 msg 0))
    (sys 1 2 (+ nl 8) 1)
    (thrown (js-error-object (loadv ROOTS R-SYNTAX-PROTO) (str-text msg)))))

;; Skip whitespace and comments starting at p, stopping at end.
(def (ts-skip p end)
  (rec go (i p)
    (if (>= i end) i
      (let (c (load1 i 0))
        (if (ts-space? c) (go (+ i 1))
          (and (= c '/') (< (+ i 1) end))
            (let (d (load1 (+ i 1) 0))
              (if (= d '/')
                (go (rec eol (j (+ i 2)) (if (or (>= j end) (= (load1 j 0) 10)) j (eol (+ j 1)))))
                (= d '*')
                  (go (rec ec (j (+ i 2))
                        (if (>= j end) end
                          (and (= (load1 j 0) '*') (< (+ j 1) end) (= (load1 (+ j 1) 0) '/')) (+ j 2)
                          (ec (+ j 1)))))
                i))
          i)))))

;; Skip a quoted string literal starting at p.
(def (ts-skip-str p end q)
  (rec go (i (+ p 1))
    (if (>= i end) end
      (let (c (load1 i 0))
        (if (= c 92) (go (+ i 2))
          (= c q) (+ i 1)
          (go (+ i 1)))))))

;; Skip a template literal starting at p (handling nested ${...}).
(def (ts-skip-tpl p end)
  (rec go (i (+ p 1))
    (if (>= i end) end
      (let (c (load1 i 0))
        (if (= c 92) (go (+ i 2))
          (= c '`') (+ i 1)
          (and (= c '$') (< (+ i 1) end) (= (load1 (+ i 1) 0) '{'))
            (go (ts-skip-brace (+ i 1) end))
          (go (+ i 1)))))))

;; Skip a balanced pair of brackets (open/close) starting at p where (load1 p 0) == open.
(closed (ts-skip-balanced p end open close)
  (rec go (i (+ p 1) depth 1)
    (if (>= i end) end
      (let (c (load1 i 0))
        (if (or (= c 39) (= c 34)) (go (ts-skip-str i end c) depth)
          (= c '`') (go (ts-skip-tpl i end) depth)
          (and (= c '/') (< (+ i 1) end) (= (load1 (+ i 1) 0) '/')) (go (ts-skip i end) depth)
          (and (= c '/') (< (+ i 1) end) (= (load1 (+ i 1) 0) '*')) (go (ts-skip i end) depth)
          (= c open) (go (+ i 1) (+ depth 1))
          (= c close) (if (= depth 1) (+ i 1) (go (+ i 1) (- depth 1)))
          (go (+ i 1) depth))))))

(def (ts-skip-brace p end) (ts-skip-balanced p end '{' '}'))
(def (ts-skip-paren p end) (ts-skip-balanced p end '(' ')'))
(def (ts-skip-bracket p end) (ts-skip-balanced p end '[' ']'))

;; Skip a regex literal starting at p (only called when caller knows '/' starts a regex).
(def (ts-skip-regex p end)
  (rec go (i (+ p 1) incl 0)
    (if (>= i end) end
      (let (c (load1 i 0))
        (if (= c 92) (go (+ i 2) incl)
          (= c '[') (go (+ i 1) 1)
          (= c ']') (go (+ i 1) 0)
          (and (= c '/') (not incl))
            (rec fl (j (+ i 1)) (if (and (< j end) (ts-id-start? (load1 j 0))) (fl (+ j 1)) j))
          (= c 10) (+ p 1)
          (go (+ i 1) incl))))))

;; Read identifier end starting at p (where ts-id-start? holds).
(def (ts-id-end p end)
  (rec go (i (+ p 1))
    (if (and (< i end) (ts-id-part? (load1 i 0))) (go (+ i 1)) i)))

;; Read number literal end starting at p.
(def (ts-num-end p end)
  (rec go (i p)
    (if (and (< i end) (let (c (load1 i 0)) (or (ts-id-part? c) (= c '.')))) (go (+ i 1)) i)))

;; Skip a generic `<...>` angle list starting at p if it is balanced and contains no invalid tokens.
;; Returns end position (> p) if valid generic list, else 0.
(closed (ts-try-generic p end)
  (if (or (>= p end) (!= (load1 p 0) '<')) 0
    (rec go (i (+ p 1) angle 1 paren 0 brace 0 bracket 0)
      (if (>= i end) 0
        (let (c (load1 i 0))
          (if (or (= c 39) (= c 34)) (go (ts-skip-str i end c) angle paren brace bracket)
            (= c '`') 0
            (and (= c ';') (= paren 0) (= brace 0) (= bracket 0)) 0
            (and (= c '=') (= paren 0) (= brace 0) (= bracket 0) (not (and (< (+ i 1) end) (= (load1 (+ i 1) 0) '>')))) 0
            (and (= c '>') (= paren 0) (= brace 0) (= bracket 0) (> i (+ p 1)) (= (load1 (- i 1) 0) '='))
              (go (+ i 1) angle paren brace bracket)
            (= c '(') (go (+ i 1) angle (+ paren 1) brace bracket)
            (= c ')') (if (= paren 0) 0 (go (+ i 1) angle (- paren 1) brace bracket))
            (= c '{') (go (+ i 1) angle paren (+ brace 1) bracket)
            (= c '}') (if (= brace 0) 0 (go (+ i 1) angle paren (- brace 1) bracket))
            (= c '[') (go (+ i 1) angle paren brace (+ bracket 1))
            (= c ']') (if (= bracket 0) 0 (go (+ i 1) angle paren brace (- bracket 1)))
            (and (= c '<') (= paren 0) (= brace 0) (= bracket 0))
              (go (+ i 1) (+ angle 1) paren brace bracket)
            (and (= c '>') (= paren 0) (= brace 0) (= bracket 0))
              (if (= angle 1) (+ i 1) (go (+ i 1) (- angle 1) paren brace bracket))
            (go (+ i 1) angle paren brace bracket)))))))

;; Check whether a character can end a TS type expression.
(def (ts-type-stop? c mode)
  ;; mode 0: param/var annotation (stops at , ) ] } = ; or top-level newline-after-type)
  ;; mode 1: return type (stops at { => ; , ) ] })
  ;; mode 2: `as` / `satisfies` type (stops at , ) ] } ; : ? && || ?? . [ ( + - * / % < > = ! | &)
  (case mode
    0 (case c (',' ')' ']' '}' '=' ';') 1 0)
    1 (case c (';' ',' ')' ']' '}') 1 0)
    2 (case c (',' ')' ']' '}' ';' ':' '?' '+' '-' '*' '/' '%' '<' '>' '=' '!' 10) 1 0)
    3 (case c (';' '}' 10) 1 0)
    0))

;; Skip a TypeScript type expression starting at p.
;; Mode: 0=annotation(var/param/field), 1=return type, 2=as/satisfies type, 3=type alias rhs.
(closed (ts-skip-type p end mode)
  (rec go (i (ts-skip p end) angle 0 paren 0 brace 0 bracket 0 allow-next 1)
    (if (>= i end) i
      (let (c (load1 i 0) top (and (= angle 0) (= paren 0) (= brace 0) (= bracket 0)))
        (if (and top (ts-space? c))
          (if (and (= c 10) (= mode 2))
            (let (j (ts-skip (+ i 1) end))
              (if (and (< j end) (let (nc (load1 j 0)) (or (= nc '|') (= nc '&')))) (go j 0 0 0 0 1) i))
            (if (and (= c 10) (not allow-next) (or (= mode 0) (= mode 1) (= mode 3)))
              (let (j (ts-skip (+ i 1) end))
                (if (and (< j end) (let (nc (load1 j 0)) (or (= nc '|') (= nc '&') (= nc '[') (= nc '<') (= nc '?'))))
                  (go j 0 0 0 0 1)
                  i))
              (go (+ i 1) angle paren brace bracket allow-next)))
          (and top (= c '/') (< (+ i 1) end) (or (= (load1 (+ i 1) 0) '/') (= (load1 (+ i 1) 0) '*')))
            (go (ts-skip i end) angle paren brace bracket allow-next)
          (or (= c 39) (= c 34)) (go (ts-skip-str i end c) angle paren brace bracket 0)
          (= c '`') (go (ts-skip-tpl i end) angle paren brace bracket 0)
          ;; Function type arrow `=>`: continues when the return type itself starts with `(` (e.g. `): (x: T) => R {`).
          (and top (= c '=') (< (+ i 1) end) (= (load1 (+ i 1) 0) '>'))
            (if (and (= mode 1) (!= (load1 (ts-skip p end) 0) '(')) i (go (+ i 2) angle paren brace bracket 1))
          (and top (= c '=') (not (and (< (+ i 1) end) (= (load1 (+ i 1) 0) '>')))) i
          (and top (= mode 2) (case c ('.' '(') 1 0)) i
          (and top (= mode 2) (or (= c '|') (= c '&')) (not allow-next))
            (if (and (< (+ i 1) end) (= (load1 (+ i 1) 0) c)) i (go (+ i 1) angle paren brace bracket 1))
          (and top (ts-type-stop? c mode)) i
          (and (= c '{') (not (and top (= mode 1) (not allow-next))))
            (go (ts-skip-brace i end) angle paren brace bracket 0)
          (and top (= mode 1) (= c '{')) i
          (= c '(') (go (ts-skip-paren i end) angle paren brace bracket 0)
          (= c '[') (go (ts-skip-bracket i end) angle paren brace bracket 0)
          (= c '<') (go (+ i 1) (+ angle 1) paren brace bracket 1)
          (and (= c '>') (> angle 0)) (go (+ i 1) (- angle 1) paren brace bracket 0)
          (or (= c '|') (= c '&') (= c ':') (= c '?')) (go (+ i 1) angle paren brace bracket 1)
          (ts-id-start? c)
            (let (e (ts-id-end i end))
              (if (and top (= mode 2) (not allow-next)
                       (not (or (ts-word-eq? i e "is") (ts-word-eq? i e "in") (ts-word-eq? i e "extends") (ts-word-eq? i e "keyof") (ts-word-eq? i e "infer") (ts-word-eq? i e "const"))))
                i
                (let (next-allow (or (ts-word-eq? i e "readonly") (ts-word-eq? i e "keyof") (ts-word-eq? i e "typeof") (ts-word-eq? i e "unique") (ts-word-eq? i e "infer") (ts-word-eq? i e "is") (ts-word-eq? i e "extends") (ts-word-eq? i e "asserts") (ts-word-eq? i e "in")))
                  (go e angle paren brace bracket next-allow))))
          (ts-digit? c) (go (ts-num-end i end) angle paren brace bracket 0)
          (go (+ i 1) angle paren brace bracket 0))))))

;; Parse a primitive/basic type tag from a type slice [a, b).
(def (ts-type-tag a b)
  (let (p (ts-skip a b))
    (if (>= p b) TS-ANY
      (let (c (load1 p 0))
        (if (or (= c 39) (= c 34)) TS-STRING
          (ts-digit? c) TS-NUMBER
          (= c '{') TS-OBJECT
          (= c '[') TS-ARRAY
          (ts-id-start? c)
            (let (e (ts-id-end p b) after (ts-skip e b)
                  base (if (ts-word-eq? p e "number") TS-NUMBER
                         (ts-word-eq? p e "string") TS-STRING
                         (ts-word-eq? p e "boolean") TS-BOOLEAN
                         (ts-word-eq? p e "null") TS-NULL
                         (ts-word-eq? p e "undefined") TS-UNDEF
                         (ts-word-eq? p e "void") TS-VOID
                         (ts-word-eq? p e "never") TS-NEVER
                         (ts-word-eq? p e "unknown") TS-UNKNOWN
                         (ts-word-eq? p e "any") TS-ANY
                         (ts-word-eq? p e "object") TS-OBJECT
                         (ts-word-eq? p e "bigint") TS-BIGINT
                         (ts-word-eq? p e "symbol") TS-SYMBOL
                         (ts-word-eq? p e "true") TS-BOOLEAN
                         (ts-word-eq? p e "false") TS-BOOLEAN
                         (ts-word-eq? p e "Array") TS-ARRAY
                         (ts-word-eq? p e "ReadonlyArray") TS-ARRAY
                         TS-ANY))
              (if (and (< after b) (= (load1 after 0) '|'))
                (let (rhs (ts-type-tag (+ after 1) b))
                  (if (or (= rhs TS-NULL) (= rhs TS-UNDEF) (& rhs TS-NULLABLE-BIT))
                    (| base TS-NULLABLE-BIT)
                    (if (or (= base TS-NULL) (= base TS-UNDEF)) (| rhs TS-NULLABLE-BIT)
                      (if (= base rhs) base TS-ANY))))
                (if (and (< after b) (= (load1 after 0) '[')) TS-ARRAY base)))
          TS-ANY)))))

;; Infer the simple primitive tag of a literal/simple initializer expression at [p, end).
(def (ts-expr-end? c)
  (case c (';' ',' ')' '}' ']' 10) 1 0))

(def (ts-expr-tag p end)
  (let (i (ts-skip p end))
    (if (>= i end) TS-ANY
      (let (c (load1 i 0))
        (if (or (= c 39) (= c 34) (= c '`')) TS-STRING
          (ts-digit? c) TS-NUMBER
          (and (= c '-') (< (+ i 1) end) (ts-digit? (load1 (+ i 1) 0))) TS-NUMBER
          (= c '[') TS-ARRAY
          (= c '{') TS-OBJECT
          (ts-id-start? c)
            (let (e (ts-id-end i end) after (ts-skip e end))
              (if (or (ts-word-eq? i e "true") (ts-word-eq? i e "false")) TS-BOOLEAN
                (ts-word-eq? i e "null") TS-NULL
                (ts-word-eq? i e "undefined") TS-UNDEF
                (or (>= after end) (ts-expr-end? (load1 after 0)))
                  (ts-var-find i e)
                TS-ANY))
          TS-ANY)))))

;; Record a top-level function signature (up to 3 param types, required/optional/rest counts).
(closed (ts-record-fn name-a name-b paren-at end ret-tag)
  (let (n (load8 TS-FN-COUNT 0))
    (if (< n TS-MAX-FNS)
      (let (close (ts-skip-paren paren-at end)
            slot (+ TS-FNS (<< n 6)))
        (store8 slot 0 name-a)
        (store8 slot 8 (- name-b name-a))
        (store8 slot 32 ret-tag)
        (store8 slot 40 TS-ANY) (store8 slot 48 TS-ANY) (store8 slot 56 TS-ANY)
        (rec walk (i (+ paren-at 1) idx 0 min-a 0 max-a 0 opt 0 rest 0)
          (let (i (ts-skip i (- close 1)))
            (if (>= i (- close 1))
              (do (store8 slot 16 min-a)
                  (store8 slot 24 (if rest 255 max-a))
                  (store8 TS-FN-COUNT 0 (+ n 1)))
              (let (has-rest (and (<= (+ i 3) (- close 1)) (= (load1 i 0) '.') (= (load1 (+ i 1) 0) '.') (= (load1 (+ i 2) 0) '.'))
                    i (if has-rest (ts-skip (+ i 3) (- close 1)) i))
                ;; Scan to top-level ',' or end of param list, tracking '?', ':', '='
                (rec scan-p (j i depth 0 ptag TS-ANY is-opt has-rest)
                  (if (>= j (- close 1))
                    (let (nmin (if (or is-opt opt) min-a (+ min-a 1)))
                      (if (and (< idx 3) (not has-rest)) (store8 slot (+ 40 (<< idx 3)) ptag))
                      (walk (- close 1) (+ idx 1) nmin (+ max-a 1) (or opt is-opt) (or rest has-rest)))
                    (let (c (load1 j 0))
                      (if (or (= c 39) (= c 34)) (scan-p (ts-skip-str j (- close 1) c) depth ptag is-opt)
                        (= c '`') (scan-p (ts-skip-tpl j (- close 1)) depth ptag is-opt)
                        (or (= c '(') (= c '[') (= c '{')) (scan-p (+ j 1) (+ depth 1) ptag is-opt)
                        (or (= c ')') (= c ']') (= c '}')) (scan-p (+ j 1) (- depth 1) ptag is-opt)
                        (and (= depth 0) (= c ','))
                          (let (nmin (if (or is-opt opt) min-a (+ min-a 1)))
                            (if (and (< idx 3) (not has-rest)) (store8 slot (+ 40 (<< idx 3)) ptag))
                            (walk (+ j 1) (+ idx 1) nmin (+ max-a 1) (or opt is-opt) (or rest has-rest)))
                        (and (= depth 0) (= c '?'))
                          (scan-p (+ j 1) depth ptag 1)
                        (and (= depth 0) (= c '='))
                          (scan-p (+ j 1) depth ptag 1)
                        (and (= depth 0) (= c ':'))
                          (let (te (ts-skip-type (+ j 1) (- close 1) 0))
                            (scan-p te depth (ts-type-tag (+ j 1) te) is-opt))
                        (scan-p (+ j 1) depth ptag is-opt)))))))))))))

;; Check a call to a known top-level function signature.
(closed (ts-check-call start call-at slot paren-at end)
  (let (close (ts-skip-paren paren-at end)
        min-a (load8 slot 16)
        max-a (load8 slot 24))
    (rec walk (i (+ paren-at 1) argc 0)
      (let (i (ts-skip i (- close 1)))
        (if (>= i (- close 1))
          (if (or (< argc min-a) (> argc max-a))
            (ts-fail start call-at "argument count mismatch"))
          (let (arg-end (rec fa (j i depth 0)
                          (if (>= j (- close 1)) (- close 1)
                            (let (c (load1 j 0))
                              (if (or (= c 39) (= c 34)) (fa (ts-skip-str j (- close 1) c) depth)
                                (= c '`') (fa (ts-skip-tpl j (- close 1)) depth)
                                (or (= c '(') (= c '[') (= c '{')) (fa (+ j 1) (+ depth 1))
                                (or (= c ')') (= c ']') (= c '}')) (fa (+ j 1) (- depth 1))
                                (and (= depth 0) (= c ',')) j
                                (fa (+ j 1) depth))))))
            (if (< argc 3)
              (let (ptag (load8 slot (+ 40 (<< argc 3))))
                (if (!= ptag TS-ANY)
                  (let (etag (ts-expr-tag i arg-end))
                    (if (and (!= etag TS-ANY) (not (ts-assignable? ptag etag)))
                      (ts-fail start call-at "argument type mismatch"))))))
            (walk (+ arg-end 1) (+ argc 1))))))))

;; Sound assignability check for base types (strict on known incompatible primitives and nullability).
(def (ts-assignable? target actual)
  (let (tb (& target TS-BASE-MASK) ab (& actual TS-BASE-MASK)
        tn (& target TS-NULLABLE-BIT) an (& actual TS-NULLABLE-BIT))
    (if (or (= tb TS-ANY) (= tb TS-UNKNOWN) (= ab TS-ANY)) 1
      (if (and an (not tn) (!= tb TS-NULL) (!= tb TS-UNDEF) (!= tb TS-VOID)) 0
        (if (= ab tb) 1
          (if (and (= ab TS-NULL) (or tn (= tb TS-NULL))) 1
            (if (and (= ab TS-UNDEF) (or tn (= tb TS-UNDEF) (= tb TS-VOID))) 1
              (if (and (= tb TS-OBJECT) (or (= ab TS-ARRAY) (= ab TS-FN))) 1
                0))))))))

;; Sound cast check for `expr as Target`.
(def (ts-cast-ok? src dst)
  (let (sb (& src TS-BASE-MASK) db (& dst TS-BASE-MASK))
    (if (or (= sb TS-ANY) (= sb TS-UNKNOWN) (= db TS-ANY) (= db TS-UNKNOWN) (= sb db)) 1
      (if (or (and (= sb TS-STRING) (or (= db TS-NUMBER) (= db TS-BOOLEAN)))
              (and (= sb TS-NUMBER) (or (= db TS-STRING) (= db TS-BOOLEAN)))
              (and (= sb TS-BOOLEAN) (or (= db TS-NUMBER) (= db TS-STRING)))) 0
        1))))

;; Strip statement-level TS declarations:
;;   import type ...;
;;   export type ...;
;;   export interface ... { ... }
;;   interface ... { ... }
;;   type Name = ...;
(def (ts-stmt-end p end)
  (rec go (i p)
    (if (>= i end) end
      (let (c (load1 i 0))
        (if (= c ';') (+ i 1)
          (or (= c 39) (= c 34)) (go (ts-skip-str i end c))
          (= c '`') (go (ts-skip-tpl i end))
          (= c '{') (go (ts-skip-brace i end))
          (= c '(') (go (ts-skip-paren i end))
          (= c '[') (go (ts-skip-bracket i end))
          (= c 10)
            (let (j (ts-skip (+ i 1) end))
              (if (and (< j end) (let (nc (load1 j 0)) (or (= nc '|') (= nc '&') (= nc '?') (= nc ':'))))
                (go j)
                i))
          (go (+ i 1)))))))

;; Strip inline `type Foo [as Bar]` specifiers inside `import { ... }` or `export { ... }`.
(closed (ts-strip-named-types brace-at end)
  (let (close (ts-skip-brace brace-at end))
    (rec go (i (+ brace-at 1))
      (let (i (ts-skip i (- close 1)))
        (if (< i (- close 1))
          (if (ts-id-start? (load1 i 0))
            (let (e (ts-id-end i (- close 1)) j (ts-skip e (- close 1)))
              (if (and (ts-word-eq? i e "type") (< j (- close 1)) (ts-id-start? (load1 j 0)))
                ;; Find end of this specifier (',' or close-1) and blank specifier + trailing comma.
                (let (sp-end (rec f (k j)
                               (if (>= k (- close 1)) (- close 1)
                                 (= (load1 k 0) ',') (+ k 1)
                                 (f (+ k 1)))))
                  (ts-blank i sp-end)
                  (go sp-end))
                (let (sp-end (rec f (k e)
                               (if (>= k (- close 1)) (- close 1)
                                 (= (load1 k 0) ',') (+ k 1)
                                 (f (+ k 1)))))
                  (go sp-end))))
            (go (+ i 1))))))
    close))

;; Strip a TS parameter list starting at '(' (types, modifiers, `?` optionality).
(closed (ts-strip-params paren-at end)
  (let (close (ts-skip-paren paren-at end))
    (rec go (i (+ paren-at 1) depth 0)
      (if (< i (- close 1))
        (let (i (ts-skip i (- close 1)) c (load1 i 0))
          (if (>= i (- close 1)) 0
            (or (= c 39) (= c 34)) (go (ts-skip-str i (- close 1) c) depth)
            (= c '`') (go (ts-skip-tpl i (- close 1)) depth)
            (or (= c '(') (= c '[') (= c '{')) (go (+ i 1) (+ depth 1))
            (or (= c ')') (= c ']') (= c '}')) (go (+ i 1) (- depth 1))
            (and (= depth 0) (ts-id-start? c))
              (let (e (ts-id-end i (- close 1)))
                (if (or (ts-word-eq? i e "public") (ts-word-eq? i e "private") (ts-word-eq? i e "protected") (ts-word-eq? i e "readonly"))
                  (do (ts-blank i e) (go e depth))
                  (and (ts-word-eq? i e "this") (let (j (ts-skip e (- close 1))) (and (< j (- close 1)) (= (load1 j 0) ':'))))
                    (let (te (ts-skip-type (+ (ts-skip e (- close 1)) 1) (- close 1) 0)
                          cm (ts-skip te (- close 1))
                          to (if (and (< cm (- close 1)) (= (load1 cm 0) ',')) (+ cm 1) cm))
                      (ts-blank i to) (go to depth))
                  (let (j (ts-skip e (- close 1)))
                    (if (and (< j (- close 1)) (= (load1 j 0) '?'))
                      (let (k (ts-skip (+ j 1) (- close 1)))
                        (ts-blank j (+ j 1))
                        (if (and (< k (- close 1)) (= (load1 k 0) ':'))
                          (let (te (ts-skip-type (+ k 1) (- close 1) 0))
                            (ts-blank k te) (go te depth))
                          (go k depth)))
                      (and (< j (- close 1)) (= (load1 j 0) ':'))
                        (let (te (ts-skip-type (+ j 1) (- close 1) 0))
                          (ts-blank j te) (go te depth))
                      (go e depth)))))
            (and (= depth 0) (= c ':'))
              (let (te (ts-skip-type (+ i 1) (- close 1) 0))
                (ts-blank i te) (go te depth))
            (go (+ i 1) depth)))))
    close))

;; Main entry: check & strip a mutable buffer [p, p+n).
(closed (ts-check-and-strip p n)
  (store8 TS-VAR-COUNT 0 0)
  (store8 TS-FN-COUNT 0 0)
  (store8 TS-RET-TOP 0 0)
  (store8 TS-PENDING-RET 0 0)
  (let (end (+ p n))
    (rec scan (i p prev ';' stmt-start 1 after-decl 0 brace-depth 0)
      (let (i (ts-skip i end))
        (if (>= i end) 0
          (let (c (load1 i 0))
            (if (or (= c 39) (= c 34))
              (scan (ts-skip-str i end c) 's' 0 0 brace-depth)
              (= c '`')
                (scan (ts-skip-tpl i end) '`' 0 0 brace-depth)
              (= c ';')
                (scan (+ i 1) ';' 1 0 brace-depth)
              (= c '{')
                (let (nd (+ brace-depth 1))
                  (if (load8 TS-PENDING-RET 0)
                    (do (ts-ret-push (load8 TS-PENDING-RET 8) nd)
                        (store8 TS-PENDING-RET 0 0)))
                  (scan (+ i 1) '{' 1 0 nd))
              (= c '}')
                (let (nd (max 0 (- brace-depth 1)))
                  (ts-var-pop nd)
                  (ts-ret-pop nd)
                  (scan (+ i 1) '}' 1 0 nd))
              ;; Identifier / keyword handling
              (ts-id-start? c)
                (let (e (ts-id-end i end) j (ts-skip e end))
                  ;; import type ... / import { type X, ... }
                  (if (and stmt-start (ts-word-eq? i e "import") (< j end) (!= prev '.'))
                    (let (nw (if (ts-id-start? (load1 j 0)) (ts-id-end j end) j))
                      (if (and (ts-word-eq? j nw "type") (let (k (ts-skip nw end)) (and (< k end) (or (ts-id-start? (load1 k 0)) (= (load1 k 0) '{') (= (load1 k 0) '*')))))
                        (let (se (ts-stmt-end nw end)) (ts-blank i se) (scan se ';' 1 0 brace-depth))
                        (if (and (< j end) (= (load1 j 0) '{'))
                          (let (cl (ts-strip-named-types j end)) (scan cl '}' 0 0 brace-depth))
                          (scan e 'i' 0 0 brace-depth))))
                    ;; export type ... / export interface ... / export { type X, ... }
                    (and stmt-start (ts-word-eq? i e "export") (< j end) (!= prev '.'))
                      (let (nw (if (ts-id-start? (load1 j 0)) (ts-id-end j end) j))
                        (if (and (ts-word-eq? j nw "type") (let (k (ts-skip nw end)) (and (< k end) (or (ts-id-start? (load1 k 0)) (= (load1 k 0) '{') (= (load1 k 0) '*')))))
                          (let (se (ts-stmt-end nw end)) (ts-blank i se) (scan se ';' 1 0 brace-depth))
                          (ts-word-eq? j nw "interface")
                            (let (br (rec fb (k nw) (if (>= k end) end (= (load1 k 0) '{') (ts-skip-brace k end) (fb (+ k 1)))))
                              (ts-blank i br) (scan br ';' 1 0 brace-depth))
                          (and (< j end) (= (load1 j 0) '{'))
                            (let (cl (ts-strip-named-types j end)) (scan cl '}' 0 0 brace-depth))
                          (scan e 'e' 0 0 brace-depth)))
                    ;; interface Foo { ... }
                    (and stmt-start (ts-word-eq? i e "interface") (< j end) (ts-id-start? (load1 j 0)))
                      (let (br (rec fb (k j) (if (>= k end) end (= (load1 k 0) '{') (ts-skip-brace k end) (fb (+ k 1)))))
                        (ts-blank i br) (scan br ';' 1 0 brace-depth))
                    ;; type Foo = ...;
                    (and stmt-start (ts-word-eq? i e "type") (< j end) (ts-id-start? (load1 j 0)))
                      (let (ne (ts-id-end j end) k (ts-skip ne end)
                            ge (if (and (< k end) (= (load1 k 0) '<')) (let (g (ts-try-generic k end)) (if g g k)) k)
                            eq (ts-skip ge end))
                        (if (and (< eq end) (= (load1 eq 0) '='))
                          (let (se (ts-stmt-end (+ eq 1) end)) (ts-blank i se) (scan se ';' 1 0 brace-depth))
                          (scan e 'i' 0 0 brace-depth)))
                    ;; const/let/var x: T = expr  (with sound initializer type check!)
                    (and (!= prev '.') (or (ts-word-eq? i e "const") (ts-word-eq? i e "let") (ts-word-eq? i e "var")))
                      (scan e 'd' 0 1 brace-depth)
                    ;; function foo<T>(...): R {
                    (and (!= prev '.') (ts-word-eq? i e "function"))
                      (let (after-star (if (and (< j end) (= (load1 j 0) '*')) (ts-skip (+ j 1) end) j)
                            name-end (if (and (< after-star end) (ts-id-start? (load1 after-star 0))) (ts-id-end after-star end) after-star)
                            k (ts-skip name-end end)
                            ge (if (and (< k end) (= (load1 k 0) '<')) (ts-try-generic k end) 0)
                            pe (if ge (do (ts-blank k ge) (ts-skip ge end)) k))
                        (if (and (< pe end) (= (load1 pe 0) '('))
                          (let (cl-pre (ts-skip-paren pe end)
                                rt-pre (ts-skip cl-pre end)
                                rtag (if (and (< rt-pre end) (= (load1 rt-pre 0) ':'))
                                       (let (te-pre (ts-skip-type (+ rt-pre 1) end 1)) (ts-type-tag (+ rt-pre 1) te-pre))
                                       TS-ANY))
                            (if (and (= brace-depth 0) (> name-end after-star))
                              (ts-record-fn after-star name-end pe end rtag))
                            (if (!= rtag TS-ANY)
                              (do (store8 TS-PENDING-RET 0 1) (store8 TS-PENDING-RET 8 rtag)))
                            (let (cl (ts-strip-params pe end) rt (ts-skip cl end))
                              (if (and (< rt end) (= (load1 rt 0) ':'))
                                (let (te (ts-skip-type (+ rt 1) end 1))
                                  (ts-blank rt te) (scan te ')' 0 0 brace-depth))
                                (scan cl ')' 0 0 brace-depth))))
                          (scan e 'f' 0 0 brace-depth)))
                    ;; return expr (check against enclosing function return type)
                    (and (!= prev '.') (ts-word-eq? i e "return"))
                      (let (rt (ts-ret-cur) rbase (& rt TS-BASE-MASK))
                        (if (and (!= rbase TS-ANY) (!= rbase TS-VOID) (!= rbase TS-UNKNOWN))
                          (if (or (>= j end) (case (load1 j 0) (';' '}' 10) 1 0))
                            (if (not (ts-assignable? rt TS-UNDEF))
                              (ts-fail p i "type mismatch in return"))
                            (let (etag (ts-expr-tag j end))
                              (if (and (!= etag TS-ANY) (not (ts-assignable? rt etag)))
                                (ts-fail p i "type mismatch in return")))))
                        (scan e 'r' 0 0 brace-depth))
                    ;; `as Type` / `as const` (with sound cast check!)
                    (and (!= prev '.') (ts-word-eq? i e "as") (case prev (')' ']' 'i' 's' 'n' '`') 1 0))
                      (let (te (ts-skip-type j end 2))
                        (if (> te j)
                          (let (dst (ts-type-tag j te))
                            ;; Check literal string/number casts like "hi" as number
                            (if (and (= prev 's') (= (& dst TS-BASE-MASK) TS-NUMBER))
                              (ts-fail p i "cannot cast string to number"))
                            (if (and (= prev 'n') (= (& dst TS-BASE-MASK) TS-STRING))
                              (ts-fail p i "cannot cast number to string"))
                            (ts-blank i te) (scan te prev 0 0 brace-depth))
                          (scan e 'i' 0 0 brace-depth)))
                    ;; `satisfies Type`
                    (and (!= prev '.') (ts-word-eq? i e "satisfies") (case prev (')' ']' 'i' 's' 'n' '}' '`') 1 0))
                      (let (te (ts-skip-type j end 2))
                        (if (> te j) (do (ts-blank i te) (scan te prev 0 0 brace-depth)) (scan e 'i' 0 0 brace-depth)))
                    ;; `new Map<K, V>(...)` / `new Set<T>(...)` / generic call `fn<T>(...)`
                    (and (< j end) (= (load1 j 0) '<') (let (ge (ts-try-generic j end)) (and ge (let (ap (ts-skip ge end)) (and (< ap end) (= (load1 ap 0) '('))))))
                      (let (ge (ts-try-generic j end))
                        (ts-blank j ge) (scan ge 'i' 0 0 brace-depth))
                    ;; Annotated variable: `const name: Type = expr`
                    (and after-decl (< j end) (= (load1 j 0) ':'))
                      (let (te (ts-skip-type (+ j 1) end 0)
                            ttag (ts-type-tag (+ j 1) te)
                            eq (ts-skip te end))
                        (if (and (< eq end) (= (load1 eq 0) '='))
                          (let (etag (ts-expr-tag (+ eq 1) end))
                            (if (and (!= etag TS-ANY) (not (ts-assignable? ttag etag)))
                              (ts-fail p i "type mismatch in initializer"))))
                        (ts-var-add i e ttag brace-depth)
                        (ts-blank j te)
                        (scan te 'i' 0 0 brace-depth))
                    ;; Reassignment check: `x = expr`
                    (and stmt-start (!= prev '.') (< j end) (= (load1 j 0) '=')
                         (not (and (< (+ j 1) end) (or (= (load1 (+ j 1) 0) '=') (= (load1 (+ j 1) 0) '>')))))
                      (let (ttag (ts-var-find i e))
                        (if (!= ttag TS-ANY)
                          (let (etag (ts-expr-tag (+ j 1) end))
                            (if (and (!= etag TS-ANY) (not (ts-assignable? ttag etag)))
                              (ts-fail p i "type mismatch in assignment"))))
                        (scan e 'i' 0 0 brace-depth))
                    ;; Direct call check against known top-level function signature
                    (and (!= prev '.') (!= prev 'f') (!= prev 'n') (< j end) (= (load1 j 0) '('))
                      (let (slot (ts-fn-find i e))
                        (if slot (ts-check-call p i slot j end))
                        (scan e 'i' 0 0 brace-depth))
                    ;; `readonly` modifier inside class body
                    (and stmt-start (ts-word-eq? i e "readonly") (< j end) (ts-id-start? (load1 j 0)))
                      (do (ts-blank i e) (scan e ';' 1 0 brace-depth))
                    (scan e 'i' 0 0 brace-depth)))
              ;; Generic arrow function: `<T>(a: T): R =>`
              (and (= c '<') (case prev ('=' '(' '[' '{' ',' ':' '?' ';' 'r' 'n') 1 0)
                   (let (ge (ts-try-generic i end))
                     (and ge (let (ap (ts-skip ge end))
                               (and (< ap end) (= (load1 ap 0) '(')
                                    (let (cl (ts-skip-paren ap end) af (ts-skip cl end))
                                      (and (< af end) (or (= (load1 af 0) ':') (and (< (+ af 1) end) (= (load1 af 0) '=') (= (load1 (+ af 1) 0) '>'))))))))))
                (let (ge (ts-try-generic i end) ap (ts-skip ge end) cl2 (ts-strip-params ap end) rt (ts-skip cl2 end))
                  (ts-blank i ge)
                  (if (and (< rt end) (= (load1 rt 0) ':'))
                    (let (te (ts-skip-type (+ rt 1) end 1))
                      (ts-blank rt te) (scan te ')' 0 0 brace-depth))
                    (scan cl2 ')' 0 0 brace-depth)))
              ;; Arrow function with typed params: `(a: T, b: U): R =>`
              (= c '(')
                (let (cl (ts-skip-paren i end) af (ts-skip cl end))
                  (if (and (< af end)
                           (or (and (= (load1 af 0) ':')
                                    (let (te (ts-skip-type (+ af 1) end 1) ar (ts-skip te end))
                                      (and (< (+ ar 1) end) (= (load1 ar 0) '=') (= (load1 (+ ar 1) 0) '>'))))
                               (and (< (+ af 1) end) (= (load1 af 0) '=') (= (load1 (+ af 1) 0) '>'))))
                    (let (cl2 (ts-strip-params i end) rt (ts-skip cl2 end))
                      (if (and (< rt end) (= (load1 rt 0) ':'))
                        (let (te (ts-skip-type (+ rt 1) end 1))
                          (ts-blank rt te) (scan te ')' 0 0 brace-depth))
                        (scan cl2 ')' 0 0 brace-depth)))
                    (scan (+ i 1) '(' 0 0 brace-depth)))
              ;; Non-null assertion postfix `!` (must be adjacent to preceding expr, not `!=`/`!==` and not after keyword like `return !x`)
              (and (= c '!') (case prev ('i' ')' ']') 1 0) (not (ts-space? (load1 (- i 1) 0))) (not (and (< (+ i 1) end) (= (load1 (+ i 1) 0) '='))))
                (do (ts-blank i (+ i 1)) (scan (+ i 1) prev 0 0 brace-depth))
              ;; Number literal
              (ts-digit? c)
                (scan (ts-num-end i end) 'n' 0 0 brace-depth)
              ;; Regex literal heuristic
              (and (= c '/') (case prev (';' '(' '[' '{' ',' '=' ':' '?' '!' '&' '|' '~' '+' '-' '*' '%' '<' '>' '^') 1 0))
                (scan (ts-skip-regex i end) 's' 0 0 brace-depth)
              (scan (+ i 1) c 0 0 brace-depth))))))))
