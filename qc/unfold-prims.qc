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
; A try prim's body (its result a Result: ok, err, try) is not unfolded: the residual Blocks have no
; form for a Result's branches yet, so the use stays a call of the prim's Rust entry (qc/rust-ops.qc).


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
(define (defs-of forms) (defs-from forms 1 (table) (table) (table) (table)))
(define (defs-from forms i prims kinds words laws)
  (if (> i (len forms))
      (assoc (assoc (assoc (assoc (table) "prims" prims) "kinds" kinds) "words" words) "laws" laws)
      (let ((f (get forms i)) (next (+ i 1)))
        (cond ((and (= (head f) "defprim") (= (len f) 6))
               (defs-from forms next (assoc prims (get f 2) (if (try-kind? (get f 3)) nil (get f 6))) (assoc kinds (get f 2) (get f 3)) words laws))
              ((= (head f) "defword")
               (defs-from forms next prims kinds (assoc words (get (get f 2) 1) (list "fn" (tail-from (get f 2) 2) (get f 3))) laws))
              ((= (head f) "deflaw")
               (let ((name (get (get f 2) 1)))
                 (defs-from forms next prims kinds words (assoc laws name (conj (or (get laws name) (list)) (list (tail-from (get f 2) 2) (get f 3)))))))
              (else (defs-from forms next prims kinds words laws))))))

(define (try-kind? k) (or (= k "try") (= k "try-act")))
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

; E with the free occurrences of P replaced by V (a `let` of P shadows it in its body).
(define (subst e p v)
  (cond ((= e p) v)
        ((= (head e) "let")
         (let ((name (get (get e 2) 1)))
           (list "let" (list name (subst (get (get e 2) 2) p v)) (if (= name p) (get e 3) (subst (get e 3) p v)))))
        ((leaf? e) e)
        ((pair? e) (map-list (fn (x) (subst x p v)) e))
        (else e)))

; (fn (PARAM...) EXPR) applied to ARGS (already unfolded), then expanded: the static parameters
; substituted in EXPR, the dynamic ones let-bound around it in order. A parameter is static where
; a case dispatches on it, or its argument is fixed for the cell (an integer's forms fold).
(define (apply-fn d f args)
  (let ((params (get f 2)) (body (get f 3)))
    (expand d (wrap d params args body (statics d params args body body 1) 1))))
(define (static? d p a body) (or (fixed? a) (scrutinee? d p body)))
; A leaf `(KIND X ...)`, its kind one letter: opaque to substitution.
(define (leaf? e) (and (pair? e) (= (kind (head e)) "string") (= (len (head e)) 1)))
; The word arithmetic that only computes.
(define pure (assoc (assoc (assoc (assoc (assoc (assoc (assoc (assoc (assoc (table)
  "iadd" 1) "isub" 1) "imul" 1) "band" 1) "bor" 1) "bxor" 1) "ishl" 1) "sshr" 1) "ushr" 1))
; Fixed for the cell: an integer, a leaf of its fixed words (an instruction field, constant, jump
; target, site or register address; not a register's value or a temporary), or pure arithmetic of
; fixed operands. Pure, so computed where it is used.
(define (fixed? e)
  (cond ((int? e) 1)
        ((leaf? e) (not (or (= (head e) "r") (= (head e) "t"))))
        ((and (pair? e) (get pure (head e))) (not (any-from (fn (x) (not (fixed? x))) e 2)))
        (else nil)))
(define (statics d params args body e i)
  (cond ((> i (len params)) e)
        ((static? d (get params i) (get args i) body) (statics d params args body (subst e (get params i) (get args i)) (+ i 1)))
        (else (statics d params args body e (+ i 1)))))
(define (wrap d params args body e i)
  (cond ((> i (len params)) e)
        ((static? d (get params i) (get args i) body) (wrap d params args body e (+ i 1)))
        (else (list "let" (list (get params i) (get args i)) (wrap d params args body e (+ i 1))))))

; An expression with its defwords unfolded and its static cases resolved.
(define (expand d e)
  (cond ((not (pair? e)) e)
        ((= (head e) "case") (expand d (case-arm e 3)))
        ((= (head e) "bind") (graft (expand d (get (get e 2) 2)) (get (get e 2) 1) (expand d (get e 3))))
        ((word? d (head e))
         (let ((args (map-list (fn (x) (expand d x)) (tail-from e 2))))
           (or (lawful d (head e) args) (apply-fn d (get (get d "words") (head e)) args))))
        (else (fold (map-list (fn (x) (expand d x)) e)))))
; An opt expression E with each answer `(some V)` in tail position replaced by BODY with NAME
; bound to V: `(bind (NAME E) BODY)`, the composition of two guards.
(define (graft e name body)
  (let ((h (head e)))
    (cond ((= h "some") (list "let" (list name (get e 2)) body))
          ((= h "none") e)
          ((= h "let") (list "let" (get e 2) (graft (get e 3) name body)))
          ((= h "if") (list "if" (get e 2) (graft (get e 3) name body) (graft (get e 4) name body)))
          ((= h "seq") (conj (effects-from e 2 (list "seq")) (graft (get e (len e)) name body)))
          (else (fail (.. "unfold: a bound guard ends in " h))))))
(define (word? d h) (and (= (kind h) "string") (get (get d "words") h)))
(define (case-arm e i)
  (let ((arm (get e i)))
    (if (or (= (get arm 1) "else") (= (get arm 1) (get e 2))) (get arm 2) (case-arm e (+ i 1)))))

; ---- laws: what a word is of operands whose form is known ----

; (deflaw (WORD PATTERN...) RESULT): WORD of operands matching the PATTERNs (a symbol matches any
; operand, a leaf `(KIND X)` a leaf of that kind) is RESULT, expanded, its symbols bound.
(define (lawful d name args) (law-from d (or (get (get d "laws") name) (list)) args 1))
(define (law-from d laws args i)
  (if (> i (len laws)) nil
      (let ((env (match-all (get (get laws i) 1) args 1 (table))))
        (if env (expand d (instantiate (get (get laws i) 2) env)) (law-from d laws args (+ i 1))))))
(define (match-all pats args i env)
  (cond ((not env) nil)
        ((> i (len pats)) env)
        (else (match-all pats args (+ i 1) (match (get pats i) (get args i) env)))))
(define (match pat arg env)
  (cond ((not (pair? pat)) (assoc env pat arg))
        ((and (pair? arg) (= (len pat) (len arg)) (= (head pat) (head arg))) (match-all pat arg 2 env))
        (else nil)))
(define (instantiate e env)
  (cond ((pair? e) (map-list (fn (x) (instantiate x env)) e))
        ((and (= (kind e) "string") (not (= (get env e) nil))) (get env e))
        (else e)))

; ---- constants fold: a machine form of integers is its value ----

(define (int? x) (= (kind x) "int"))
(define (bit b) (if b 1 0))
(define (unsigned f) (fn (x y) (if (and (>= x 0) (>= y 0)) (bit (f x y)) nil)))
; The machine forms that fold, each a function of its integer operands (nil: it stays).
(define folds
  (assoc (assoc (assoc (assoc (assoc (assoc (assoc (assoc (assoc (assoc (table)
    "eq" (fn (x y) (bit (= x y))))
    "ne" (fn (x y) (bit (not (= x y)))))
    "slt" (fn (x y) (bit (< x y))))
    "sle" (fn (x y) (bit (<= x y))))
    "ult" (unsigned (fn (x y) (< x y))))
    "ugt" (unsigned (fn (x y) (> x y))))
    "iadd" (fn (x y) (+ x y)))
    "isub" (fn (x y) (- x y)))
    "word" (fn (x y) x))
    "not" (fn (x y) (bit (= x 0)))))
; A bool form with one integer operand: `and` and `or` are decided by it or are the other one.
(define (decided e x y)
  (cond ((not (int? x)) nil)
        ((= (head e) "and") (if (= x 0) 0 y))
        ((= (head e) "or") (if (= x 0) y 1))
        (else nil)))
(define (fold e)
  (let ((h (head e)) (f (get folds (head e))))
    (cond ((and (= h "if") (int? (get e 2))) (if (= (get e 2) 0) (get e 4) (get e 3)))
          ; One constant named twice: equal.
          ((and (or (= h "eq") (= h "ne")) (= (kind (get e 2)) "string") (= (get e 2) (get e 3)))
           (if (= h "eq") 1 0))
          ((and f (int? (get e 2)) (or (= (len e) 2) (int? (get e 3)))) (or (f (get e 2) (get e 3)) e))
          (else (or (decided e (get e 2) (get e 3)) (decided e (get e 3) (get e 2)) e)))))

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
; continuations, a prim the guard, and a test's condition its branch. A test whose body folded to
; a constant word (0 is false) chooses its branch outright.
(define (tail e dst then else)
  (if (and (int? e) (not dst)) (if (= e 0) else then)
  (let ((h (head e)))
    (cond ((= h "some") (if dst (list "seq" (prepend2 "set" dst (tail-from e 2)) then) then))
          ; Effects, then the answer.
          ((= h "seq") (conj (effects-from e 2 (list "seq")) (tail (get e (len e)) dst then else)))
          ((= h "none") else)
          ((= h "let") (list "let" (get e 2) (tail (get e 3) dst then else)))
          ((= h "if") (tail-if (get e 2) (get e 3) (get e 4) dst then else))
          ; A prim without a body (the rest of the work, out of line) is the guard itself.
          ((= h "prim") (list "if" (if dst (prepend2 "prim" (get e 2) (prepend2 dst (get e 3) (tail-from e 4))) e) then else))
          (dst (fail (.. "unfold: an opt body ends in " h)))
          (else (list "if" e then else))))))

; `(if C A B)` in tail position: a constant C chooses, and a C of `or`, `and` and `not` branches
; on its operands in turn (they are pure), so each check is one branch.
(define (tail-if c a b dst then else)
  (let ((g (head c)))
    (cond ((int? c) (tail (if (= c 0) b a) dst then else))
          ((= g "or") (tail-if (get c 2) a (list "if" (get c 3) a b) dst then else))
          ((= g "and") (tail-if (get c 2) (list "if" (get c 3) a b) b dst then else))
          ((= g "not") (tail-if (get c 2) b a dst then else))
          (else (list "if" c (tail a dst then else) (tail b dst then else))))))

; A prim statement: a value bound to its destination, an effect, or the prim as written.
(define (statement d b)
  (let ((name (get b 2)) (body (body-of d (get b 2))))
    (cond ((not body) (map-list (fn (a) (operand d a)) b))
          ((= (kind-of d name) "val") (list "set" (get b 3) (apply-fn d body (args-of d b 4))))
          (else (effect (apply-fn d body (args-of d b 3)))))))
; An effect's expansion as statements: its branches are statements, a constant or a sequence's
; items are as they are, and a prim is a statement (an act or sync prim nested in no operand).
(define (effect e)
  (let ((h (head e)))
    (cond ((int? e) (list "seq"))
          ((= h "if") (list "if" (get e 2) (effect (get e 3)) (if (> (len e) 3) (effect (get e 4)) (list "seq"))))
          ((= h "let") (list "let" (get e 2) (effect (get e 3))))
          ((= h "seq") (map-from effect e 2 (list "seq")))
          ((= h "prim") e)
          (else (list "do" e)))))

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
