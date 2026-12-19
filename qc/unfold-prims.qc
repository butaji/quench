; unfold-prims.qc: the static unfolding of prim Blocks into op Blocks, Block -> Block. A prim with a
; body (`(defprim NAME KIND PATH COST (fn (PARAM...) EXPR))`, qc/ops/prims.qc) is replaced at each
; use by its body: a parameter that a `case` dispatches on is static and is substituted (its case
; resolved here), every other one is let-bound once to its argument. `defword`s unfold the same
; way inside bodies. An `opt` body's `(some E [E1])` and `(none)` in tail position become the guard's
; continuations: `(seq (set DST E [E1]) THEN)` and ELSE (E1 a second payload word), after the
; effects of an enclosing `seq`. A `test` body unfolds the same, without a destination: `(some)`
; and `(none)` are THEN and ELSE, and a condition in tail position branches to them; a nested
; value or test is an expression (a test's bool as a word). Prims without a body stay as written.
;
; The residual Block forms: seq, if (on a prim guard or a machine condition), or, rt, prim, let,
; set (a destination from a machine value) and do (an effect). Mix subsumes this pass once it
; carries fact signatures: it is mix-shaped (no state; static substitution, dynamic let-binding),
; and writes nothing: loops are tail calls, the definitions a value built by assoc and conj.


(define (pair? x) (= (kind x) "table"))
(define (head x) (if (pair? x) (get x 1) nil))

; XS from index I on, each mapped by F, after the items of PREFIX.
(define (map-from f xs i prefix)
  (if (> i (len xs)) prefix (map-from f xs (+ i 1) (conj prefix (f (get xs i))))))
(define (map-list f xs) (map-from f xs 1 (list)))
(define (tail-from xs i) (map-from (fn (x) x) xs i (list)))

; ---- the definitions: prim bodies and defwords by name ----

; (defprim NAME KIND PATH COST BODY) and (defword (NAME PARAM...) EXPR), the latter as
; (fn (PARAM...) EXPR): a record of "prims" (bodies), "kinds" and "words" by name.
(define (defs-of forms) (defs-from forms 1 (table) (table) (table)))
(define (defs-from forms i prims kinds words)
  (if (> i (len forms))
      (assoc (assoc (assoc (table) "prims" prims) "kinds" kinds) "words" words)
      (let ((f (get forms i)) (next (+ i 1)))
        (cond ((and (= (head f) "defprim") (= (len f) 6))
               (defs-from forms next (assoc prims (get f 2) (get f 6)) (assoc kinds (get f 2) (get f 3)) words))
              ((= (head f) "defword")
               (defs-from forms next prims kinds (assoc words (get (get f 2) 1) (list "fn" (tail-from (get f 2) 2) (get f 3)))))
              (else (defs-from forms next prims kinds words))))))

(define (body-of d name) (get (get d "prims") name))
(define (kind-of d name) (get (get d "kinds") name))

; ---- applying a definition: static parameters substituted, dynamic ones let-bound ----

; Whether P is static in E: a case dispatches on it, or it is passed where a defword's parameter is.
(define (scrutinee? d p e)
  (and (pair? e)
       (or (and (= (head e) "case") (= (get e 2) p))
           (and (= (head e) "offset-of") (= (get e 3) p))
           (and (word? d (head e)) (passes-static? d (get (get d "words") (head e)) p e 2))
           (any-from (fn (x) (scrutinee? d p x)) e 1))))
(define (passes-static? d f p e i)
  (and (<= i (len e))
       (or (and (= (get e i) p) (scrutinee? d (get (get f 2) (- i 1)) (get f 3)))
           (passes-static? d f p e (+ i 1)))))
(define (any-from f xs i)
  (and (<= i (len xs)) (or (f (get xs i)) (any-from f xs (+ i 1)))))

(define (subst e p v)
  (cond ((= e p) v)
        ((pair? e) (map-list (fn (x) (subst x p v)) e))
        (else e)))

; (fn (PARAM...) EXPR) applied to ARGS (already unfolded), then expanded: the static parameters
; substituted in EXPR, the dynamic ones let-bound around it in order.
(define (apply-fn d f args)
  (let ((params (get f 2)) (body (get f 3)))
    (expand d (wrap d params args body (statics d params args body body 1) 1))))
(define (statics d params args body e i)
  (cond ((> i (len params)) e)
        ((scrutinee? d (get params i) body) (statics d params args body (subst e (get params i) (get args i)) (+ i 1)))
        (else (statics d params args body e (+ i 1)))))
(define (wrap d params args body e i)
  (cond ((> i (len params)) e)
        ((scrutinee? d (get params i) body) (wrap d params args body e (+ i 1)))
        (else (list "let" (list (get params i) (get args i)) (wrap d params args body e (+ i 1))))))

; An expression with its defwords unfolded and its static cases resolved.
(define (expand d e)
  (cond ((not (pair? e)) e)
        ((= (head e) "case") (expand d (case-arm e 3)))
        ((word? d (head e)) (apply-fn d (get (get d "words") (head e)) (map-list (fn (x) (expand d x)) (tail-from e 2))))
        (else (map-list (fn (x) (expand d x)) e))))
(define (word? d h) (and (= (kind h) "string") (get (get d "words") h)))
(define (case-arm e i)
  (let ((arm (get e i)))
    (if (or (= (get arm 1) "else") (= (get arm 1) (get e 2))) (get arm 2) (case-arm e (+ i 1)))))

; ---- the Block walk ----

(define (unfold-op d b)
  (let ((h (head b)))
    (cond ((or (= h "seq") (= h "rt")) (map-from (fn (x) (unfold-op d x)) b 2 (list h)))
          ((= h "if") (guarded d (get b 2) (unfold-op d (get b 3)) (if (> (len b) 3) (unfold-op d (get b 4)) (list "seq"))))
          ((= h "or") (guarded d (get b 2) (list "seq") (unfold-op d (get b 3))))
          ((= h "prim") (statement d b))
          (else b))))

(define (args-of d g from) (map-list (fn (a) (operand d a)) (tail-from g from)))

; A guard `(prim NAME [DST] ARG...)` over THEN and ELSE.
(define (guarded d g then else)
  (let ((name (get g 2)) (body (body-of d (get g 2))))
    (cond ((not body) (list "if" (map-list (fn (a) (operand d a)) g) then else))
          ((= (kind-of d name) "test") (tail (apply-fn d body (args-of d g 3)) nil then else))
          (else (tail (apply-fn d body (args-of d g 4)) (get g 3) then else)))))

; A guard body in tail position, an opt's binding DST (a test's: nil): some and none become the
; continuations, a prim the guard, and a test's condition its branch.
(define (tail e dst then else)
  (let ((h (head e)))
    (cond ((= h "some") (if dst (list "seq" (prepend2 "set" dst (tail-from e 2)) then) then))
          ; Effects, then the answer.
          ((= h "seq") (conj (effects-from e 2 (list "seq")) (tail (get e (len e)) dst then else)))
          ((= h "none") else)
          ((= h "let") (list "let" (get e 2) (tail (get e 3) dst then else)))
          ((= h "if") (list "if" (get e 2) (tail (get e 3) dst then else) (tail (get e 4) dst then else)))
          ; A prim without a body (the rest of the work, out of line) is the guard itself.
          ((= h "prim") (list "if" (if dst (prepend2 "prim" (get e 2) (prepend2 dst (get e 3) (tail-from e 4))) e) then else))
          (dst (fail (.. "unfold: an opt body ends in " h)))
          (else (list "if" e then else)))))

; A prim statement: a value bound to its destination, an effect, or the prim as written.
(define (statement d b)
  (let ((name (get b 2)) (body (body-of d (get b 2))))
    (cond ((not body) (map-list (fn (a) (operand d a)) b))
          ((= (kind-of d name) "val") (list "set" (get b 3) (apply-fn d body (args-of d b 4))))
          (else (list "do" (apply-fn d body (args-of d b 3)))))))

; An operand: a nested value or test prim with a body is its expression (a test's as a word).
(define (operand d a)
  (if (not (= (head a) "prim")) a
      (let ((body (body-of d (get a 2))) (args (args-of d a 3)))
        (cond ((not body) (prepend2 "prim" (get a 2) args))
              ((= (kind-of d (get a 2)) "test") (list "word" (apply-fn d body args)))
              (else (apply-fn d body args))))))
; The items of a seq E from I on but its last, each as a `do`, after the items of PREFIX.
(define (effects-from e i prefix)
  (if (>= i (len e)) prefix (effects-from e (+ i 1) (conj prefix (list "do" (get e i))))))
(define (prepend2 x y rest) (map-from (fn (v) v) rest 1 (list x y)))
