; mix-inline.qc: residual functions called once, inlined (part of mix-spec.qc's program, after
; mix-memo.qc). A program point reached from one place is a function only because the
; specializer memoized it; its one call becomes its body, so the residual program pays no call,
; no global lookup and no argument moves for it.
;
; A definition is inlined when one call of its own arity is the only mention of its name, it is
; not the entry, and its body leaves only through its value: no return, goto or label, no
; varargs. The call becomes (let ((p' a)...) body'), each variable the body binds renamed apart
; (its name and the definition's position), as QuenchCode's let binds in sequence. Inlining
; follows the calls down from the definitions that stay, so each body is copied once; a cycle of
; such functions no other code calls is unreachable and left out.

; The forms a body may not hold, outside the functions it makes, to stand for its call.
(define INLINE-BARRIERS (tag-set '("return" "return*" "goto" "label" "..." "nargs" "get-va" "va-from")))
; A mention of a definition other than a call of its arity counts as this many.
(define OTHER-MENTION 2)

; defs with each function called once inlined, those functions left out.
(define (inline-single defs entry)
  (let ((ds (inline-defs defs 1 entry (table))))
    (let ((once (once-called ds (mention-counts defs 1 ds (table)))))
      (if (= (next once nil) nil) defs (inline-roots defs 1 once (list))))))

; ---- which definitions ----

; Name -> (position define): the definitions a call of which may be their body.
(define (inline-defs defs i entry out)
  (if (> i (len defs))
      out
      (inline-defs defs (+ i 1) entry
                   (let ((d (get defs i)))
                     (if (and (= (get d 1) "define") (not (= (get (get d 2) 1) entry))
                              (not (barrier? (get d 2))) (not (barrier? (get d 3))))
                         (assoc out (get (get d 2) 1) (list i d))
                         out)))))

; Whether code c holds a barrier outside the functions it makes.
(define (barrier? c)
  (cond ((= (kind c) "string") (get INLINE-BARRIERS c))
        ((or (not (= (kind c) "table")) (= (get c 1) "quote") (= (get c 1) "fn")) #f)
        (else (barrier-from? c 1))))

(define (barrier-from? c i) (and (<= i (len c)) (or (barrier? (get c i)) (barrier-from? c (+ i 1)))))

; Name -> mentions of each candidate in the code of defs[i..]: 1 per call of its arity.
(define (mention-counts defs i ds out)
  (if (> i (len defs)) out (mention-counts defs (+ i 1) ds (mentions (form-code (get defs i)) ds out))))

(define (mentions c ds out)
  (cond ((= (kind c) "string") (if (get ds c) (counted out c OTHER-MENTION) out))
        ((or (not (= (kind c) "table")) (= (get c 1) "quote")) out)
        ((and (= (kind (get c 1)) "string") (get ds (get c 1)) (= (len c) (len (get (get (get ds (get c 1)) 2) 2))))
         (mentions-from c 2 ds (counted out (get c 1) 1)))
        (else (mentions-from c 1 ds out))))

(define (mentions-from c i ds out) (if (> i (len c)) out (mentions-from c (+ i 1) ds (mentions (get c i) ds out))))

(define (counted out name n) (assoc out name (+ n (or (get out name) 0))))

; Name -> (position define) of the candidates mentioned exactly once, by a call.
(define (once-called ds counts) (once-from ds counts (next ds nil) (table)))

(define (once-from ds counts k out)
  (if (= k nil)
      out
      (once-from ds counts (next ds k) (if (= (get counts k) 1) (assoc out k (get ds k)) out))))

; ---- the inlining ----

; The definitions that stay, in their order, their code with the calls of `once` inlined.
(define (inline-roots defs i once out)
  (if (> i (len defs))
      out
      (let ((d (get defs i)))
        (inline-roots defs (+ i 1) once
                      (cond ((not (= (get d 1) "define")) (conj out (inline-code d once)))
                            ((get once (get (get d 2) 1)) out)
                            (else (let ((b (inline-code (get d 3) once))) (conj out (if (= b (get d 3)) d (code2 "define" (get d 2) b))))))))))

; Code c with the calls of `once` inlined; c itself, unbuilt, while nothing in it changes.
(define (inline-code c once)
  (if (or (not (= (kind c) "table")) (= (get c 1) "quote"))
      c
      (let ((c2 (inline-scan c 1 once)))
        (if (and (= (kind (get c2 1)) "string") (get once (get c2 1))) (inlined c2 (get once (get c2 1)) once) c2))))

(define (inline-scan c i once)
  (if (> i (len c))
      c
      (let ((r (inline-code (get c i) once)))
        (if (= r (get c i))
            (inline-scan c (+ i 1) once)
            (inline-items c (+ i 1) once (conj (items-before c 1 i (tuple0)) r))))))

(define (inline-items c i once out)
  (if (> i (len c)) out (inline-items c (+ i 1) once (conj out (inline-code (get c i) once)))))

; A definition position is unique across the whole inlining pass. Encode it in base 36
; so repeated references keep a short suffix even for large generating extensions.
(define INLINE-DIGITS '("0" "1" "2" "3" "4" "5" "6" "7" "8" "9"
                        "a" "b" "c" "d" "e" "f" "g" "h" "i" "j" "k" "l" "m"
                        "n" "o" "p" "q" "r" "s" "t" "u" "v" "w" "x" "y" "z"))
(define (inline-tag n)
  (let ((base (len INLINE-DIGITS)))
    (.. (if (< n base) "." (inline-tag (// n base))) (get INLINE-DIGITS (+ 1 (% n base))))))

; Call c of the definition `pd` (position define): its body, its own calls inlined, its variables
; renamed apart. A parameter the body never assigns stands for an argument that is a constant or a
; variable, when no argument assigns; each other parameter is bound to its argument.
(define (inlined c pd once)
  (let ((d (get pd 2)) (tag (inline-tag (get pd 1))))
    (let ((names (params-for (get d 2) c 2 (and (not (barrier-in? c 2 ASSIGNS)) (get d 3)) (binders (get d 3) (table) tag) tag)))
      (bind-args (get d 2) c 2 names (renamed (inline-code (get d 3) once) names)))))

(define ASSIGNS (tag-set '("set!")))

; Whether c[i..] holds a form of `tags` (outside quotes).
(define (barrier-in? c i tags)
  (and (<= i (len c))
       (let ((x (get c i)))
         (or (and (= (kind x) "table") (not (= (get x 1) "quote")) (or (get tags (get x 1)) (barrier-in? x 1 tags)))
             (barrier-in? c (+ i 1) tags)))))

; names with each parameter of sig mapped to its argument in call c (when `body`, the body to
; check, lets it stand) or renamed.
(define (params-for sig c i body names tag)
  (if (> i (len sig))
      names
      (params-for sig c (+ i 1) body
                  (assoc names (get sig i)
                         (if (and body (or (constant? (get c i)) (= (kind (get c i)) "string")) (not (assigns? body (get sig i))))
                             (get c i)
                             (.. (get sig i) tag)))
                  tag)))

; Whether code c assigns variable v.
(define (assigns? c v)
  (and (= (kind c) "table") (not (= (get c 1) "quote"))
       (or (and (= (get c 1) "set!") (= (get c 2) v)) (assigns-from? c 1 v))))

(define (assigns-from? c i v) (and (<= i (len c)) (or (assigns? (get c i) v) (assigns-from? c (+ i 1) v))))

; The body with each parameter renamed (not standing for its argument) bound to its argument.
(define (bind-args sig c i names body)
  (bind-args-into sig c i names body (tuple0)))

(define (bind-args-into sig c i names body binds)
  (if (> i (len sig))
      (if (= (len binds) 0) body (code2 "let" binds body))
      (let ((v (if names (get names (get sig i)) (get sig i))) (x (get c i)))
        (bind-args-into sig c (+ i 1) names body
                        (if (and names (= v x)) binds (conj binds (tuple2 v x)))))))

; Name -> new name of each variable code c binds, into `out`.
(define (binders c out tag)
  (cond ((or (not (= (kind c) "table")) (= (get c 1) "quote")) out)
        (else (binders-from c 1 (binder-names c out tag) tag))))

(define (binders-from c i out tag) (if (> i (len c)) out (binders-from c (+ i 1) (binders (get c i) out tag) tag)))

(define (binder-names c out tag)
  (let ((h (get c 1)))
    (cond ((= h "let") (binders-firsts (get c 2) 1 out tag))
          ((or (= h "fn") (= h "forin")) (binders-list (get c 2) 1 out tag))
          ((= h "let-values") (binders-list (get (get c 2) 1) 1 out tag))
          ((= h "for") (assoc out (get (get c 2) 1) (.. (get (get c 2) 1) tag)))
          (else out))))

(define (binders-firsts bs i out tag)
  (if (> i (len bs)) out (binders-firsts bs (+ i 1) (assoc out (get (get bs i) 1) (.. (get (get bs i) 1) tag)) tag)))

(define (binders-list vs i out tag)
  (if (> i (len vs)) out (binders-list vs (+ i 1) (if (and (= (kind (get vs i)) "string") (not (= (get vs i) "..."))) (assoc out (get vs i) (.. (get vs i) tag)) out) tag)))

; Code c with each variable of `names` renamed.
(define (renamed c names)
  (cond ((= (kind c) "string") (let ((r (get names c))) (if (= r nil) c r)))
        ((or (not (= (kind c) "table")) (= (get c 1) "quote")) c)
        (else (renamed-from c 1 names (tuple0)))))

(define (renamed-from c i names out) (if (> i (len c)) out (renamed-from c (+ i 1) names (conj out (renamed (get c i) names)))))
