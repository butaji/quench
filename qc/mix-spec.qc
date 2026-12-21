; mix-spec.qc: the specializer of mix, the offline partial evaluator for QuenchCode (Jones, Gomard
; and Sestoft 1993, chapters 4-5). It runs over two-level programs, which mix-bta.qc makes, and is
; written in mix's own subject language, so mix specializes it: (mix spec interp) is a compiler
; and (mix spec spec) a compiler generator.
;
; A two-level node is a list headed by its tag. A static node (STATIC-TAGS) is evaluated at
; specialization time to its value (`sv`); a dynamic node becomes residual QuenchCode (`sd`).
; An environment is an array with one slot per binding of a function (the BTA numbers them): a
; static slot holds its value, a dynamic slot the name of its residual variable, a cell slot
; ("cell" var) and an escape slot (kind fn-depth while-depth). It is a value: a binding extends it
; into a new environment its scope reads (assoc), and a static set! returns the environment the
; nodes after it read (sv-env), so no callee writes its caller's environment.
;
; A function record: name, parameter slots, per-parameter dynamic flags, body, per-parameter
; assigned flags. A mutable argument needs a snapshot even when the
; callee never writes. Later arguments may write before the call, and
; a returned closure may read the parameter after its caller writes.
;
; Residual variables are "%n"; residual functions "prefix%n". Neither can be a Lua or a
; subject-program name.

(define F-NAME 1)
(define F-SLOTS 2)
(define F-DYN 3)
(define F-BODY 4)
(define F-ASSIGNED 5)

(define (tag-set names) (tags-from names 1 (table)))
(define (tags-from names i tags)
  (if (> i (len names)) tags
      (tags-from names (+ i 1) (assoc tags (get names i) #t))))

(define STATIC-TAGS (tag-set '("K" "V" "G" "IF" "LET" "DO" "SET" "WHILE" "CALL" "P1" "P2" "P3" "PN" "AND" "OR")))

; Names QuenchCode reads as forms in call position: a residual call of a global so named goes
; through (do name).
(define RESERVED
  (tag-set '("define" "fn" "let" "if" "cond" "and" "or" "do" "set!" "while" "quote" "return" "break"
             "for" "send" "+" "-" "*" "/" "//" "%" "^" "&" "|" "~" "<<" ">>" "not" "len" "get"
             "put!" ".." "table" "list" "=" "<" "<=" ">" ">=")))

(define (static? e) (get STATIC-TAGS (get e 1)))

; ---- the specialization state ----

; The two versions of a program point share only point-wide resources.
(define (new-state prefix)
  (record-of (list "prefix" prefix "supply" (list 0) "pending" (table)
                   "defs" (table) "mut" (table))))

; Each definition starts its own scope. Only a speculative definition
; collects dependencies. Its generic fallback receives no assumptions.
(define (definition-state point deps)
  (record-from point
    (list "fnd" 0 "wd" 0 "facts" (table) "names" (code-open "names")
          "lets" (code-table) "deps" deps) 1))

(define (push t v) (put! t (+ (len t) 1) v))

(define (prepend x t)
  (let ((out (code-open x)) (i 1))
    (while (<= i (len t))
      (code-add! out (get t i))
      (set! i (+ i 1)))
    out))

; `prepend` of a fresh table the caller owns (an argument list built for this call only): x is
; put in front of its items in place, with no second table.
(define (lead x t)
  (let ((i (+ (len t) 1)))
    (while (> i 1)
      (put! t i (get t (- i 1)))
      (set! i (- i 1)))
    (put! t 1 x)
    t))

; A fresh residual variable; `assigned` when a set! may write it.
(define (fresh st assigned) (fresh-named st assigned ""))

; A fresh residual variable named for messages: "x%7" for a variable the source calls x (no name:
; "%7").
(define (fresh-named st assigned name)
  ; Nested lexical contexts share one supply of distinct residual names.
  (let ((supply (get st "supply")))
    (let ((n (+ (get supply 1) 1)))
      (put! supply 1 n)
      (mark-assigned st (.. (or name "") "%" n) assigned))))

(define (mark-assigned st v assigned)
  (if assigned (put! (get st "mut") v #t))
  v)

; ---- residual values ----

; (lift v): a static value as residual code, in mix-values.qc.

; Whether residual code `c` may be copied for a variable: a constant or a variable, which no
; set! may write.
(define (atom? c st)
  (let ((k (kind c)))
    (cond ((= k "string") (not (get (get st "mut") c)))
          ((= k "table") (= (get c 1) "quote"))
          (else #t))))

(define (head c) (if (and (= (kind c) "string") (get RESERVED c)) (code1 "do" c) c))

(define SPECIAL-FORMS
  (tag-set '("define" "fn" "let" "if" "cond" "and" "or" "do" "set!" "while" "quote" "return" "break"
             "for" "send")))

; Whether `body` applies a primitive or a function to the variables `binds` makes (the head
; among them), each once and in their order, the operands before the last of them constants or
; variables no set! writes (any not reading them may follow), or sets a variable to the one it makes: then their
; codes may take their places, evaluated in the same order, and nothing they run can change
; what the operands before them read.
(define (applies-binds? binds body st)
  (and (= (kind body) "table")
       (if (= (get body 1) "set!")
           (and (= (len binds) 1) (= (get body 3) (get (get binds 1) 1)) (not (bound-by? binds (get body 2))))
           (and (not (get SPECIAL-FORMS (get body 1))) (args-take-binds? binds body st)))))

(define (args-take-binds? binds body st)
  (let ((k 1) (ok #t) (i 1))
    (while (and ok (<= i (len body)))
      (let ((a (get body i)))
        (cond ((and (<= k (len binds)) (= a (get (get binds k) 1))) (set! k (+ k 1)))
              ((bound-by? binds a) (set! ok #f))
              ((<= k (len binds)) (set! ok (or (constant? a) (and (= (kind a) "string") (not (get (get st "mut") a))))))
              (else (set! ok (not (mentions? a binds))))))
      (set! i (+ i 1)))
    (and ok (> k (len binds)))))

; Whether residual code c reads a variable binds makes.
(define (mentions? c binds)
  (if (= (kind c) "table")
      (let ((hit #f) (i 1))
        (while (and (not hit) (<= i (len c)))
          (set! hit (mentions? (get c i) binds))
          (set! i (+ i 1)))
        hit)
      (bound-by? binds c)))

; A fresh list of constants has no observable effect if its binding
; disappears. Inspect only literal arguments, since operands can call out.
(define (discardable? c)
  (or (constant? c)
      (and (= (kind c) "table") (= (get c 1) "list")
           (all-constant-from? c 2))))

(define (wrap-let binds body st)
  (if (or (= (len binds) 0)
          (and (= (len binds) 1) (constant? body) (discardable? (get (get binds 1) 2))))
      body
      (if (applies-binds? binds body st)
          (let ((out (tuple0)) (k 1) (i 1))
            (while (<= i (len body))
              (if (and (<= k (len binds)) (= (get body i) (get (get binds k) 1)))
                  (do (code-add! out (get (get binds k) 2)) (set! k (+ k 1)))
                  (code-add! out (get body i)))
              (set! i (+ i 1)))
            out)
          (code2 "let" binds body))))

(define (bound-by? binds v)
  (let ((hit #f) (i 1))
    (while (<= i (len binds))
      (if (= (get (get binds i) 1) v) (set! hit #t))
      (set! i (+ i 1)))
    hit))

; ---- static evaluation ----

(define (prim1 op a)
  (cond ((= op "not") (not a))
        ((= op "-") (- a))
        ((= op "len") (len a))
        ((= op "~") (~ a))
        ((= op "kind") (kind a))
        ((= op "op-code") (op-code a))
        (else (fail (.. "mix: no unary primitive " op)))))

(define (prim2 op a b)
  (cond ((= op "get") (get a b))
        ((= op "=") (= a b))
        ((= op "<") (< a b))
        ((= op "<=") (<= a b))
        ((= op ">") (> a b))
        ((= op ">=") (>= a b))
        ((or (= op "+") (= op "int+")) (+ a b))
        ((or (= op "-") (= op "int-")) (- a b))
        ((= op "..") (.. a b))
        ((or (= op "*") (= op "int*")) (* a b))
        ((or (= op "/") (= op "float/")) (/ a b))
        ((= op "//") (// a b))
        ((= op "%") (% a b))
        ((= op "^") (^ a b))
        ((= op "&") (& a b))
        ((= op "|") (| a b))
        ((= op "~") (~ a b))
        ((= op "<<") (<< a b))
        (else (>> a b))))

; The ternary primitives (assoc and the string concatenation) are in sv-op; their arguments are values,
; never a list of them, so an `assoc` on a unique table stays in place.
(define (sv-list e i env st)
  (let ((out (table)) (k 1))
    (while (<= i (len e))
      (put! out k (sv (get e i) env st))
      (set! k (+ k 1))
      (set! i (+ i 1)))
    out))

(define (sv e env st)
  (let ((t (get e 1)))
    (cond ((= t "K") (get e 2))
          ((= t "V") (get env (get e 2)))
          ((= t "G") (global-get (get e 2)))
          ((= t "IF") (if (sv (get e 2) env st) (sv (get e 3) env st) (sv (get e 4) env st)))
          ((= t "LET") (sv (get e 4) (assoc env (get e 2) (sv (get e 3) env st)) st))
          ((= t "DO") (sv (get e (len e)) (sv-parts e env st) st))
          ((or (= t "SET") (= t "WHILE")) (sv-env e env st) nil)
          ((= t "CELL") (sv-cell e env st))
          ((= t "CALL") (sv (get (get e 2) F-BODY) (bind-static (get e 2) e env st) st))
          ((= t "P1") (prim1 (get e 2) (sv (get e 3) env st)))
          ((= t "P2") (prim2 (get e 2) (sv (get e 3) env st) (sv (get e 4) env st)))
          ((= t "P3") (let ((op (get e 2)) (a (sv (get e 3) env st)) (b (sv (get e 4) env st)) (c (sv (get e 5) env st)))
                        (if (= op "assoc") (assoc a b c) (.. a b c))))
          ((= t "PN") (let ((op (get e 2)) (args (sv-list e 3 env st)))
                        (cond ((= op "list") args) ((= op "table") (table)) (else (concat-values args 1 "")))))
          ((= t "AND") (and (sv (get e 2) env st) (sv (get e 3) env st)))
          ((= t "OR") (or (sv (get e 2) env st) (sv (get e 3) env st)))
          (else (fail (.. "mix: not a static node: " t))))))

(define (sv-cell e env st)
  (let ((c (sx (get e 3) env st)) (mut (sv (get e 6) env st)))
    (let ((value (if (and (not mut) (get NUMBER-KINDS (kind c)))
                     c
                     (let ((v (fresh-named st mut (sv (get e 5) env st))))
                       (code-add! (get st "lets") (code v c))
                       v))))
      (sv (get e 4) (assoc env (get e 2) (list "cell" value)) st))))

(define (flush-lets prev cur body st)
  (put! st "lets" prev)
  (wrap-lets cur body))

(define (wrap-lets cur body)
  (if (> (len cur) 0) (code2 "let" cur body) body))

; The environment after static node e runs for its effect: a set! rebinds its variable for the
; nodes after it, in its do, its loop's next test and its branch's enclosing sequence.
(define (sv-env e env st)
  (let ((t (get e 1)))
    (cond ((= t "SET") (assoc env (get e 2) (sv (get e 3) env st)))
          ((= t "DO") (sv-env (get e (len e)) (sv-parts e env st) st))
          ((= t "IF") (if (sv (get e 2) env st) (sv-env (get e 3) env st) (sv-env (get e 4) env st)))
          ((= t "LET") (sv-env (get e 4) (assoc env (get e 2) (sv (get e 3) env st)) st))
          ((= t "WHILE") (sv-loop e env st))
          (else (sv e env st) env))))

; The environment after the parts of do node e but its last.
(define (sv-parts e env st)
  (let ((i 2))
    (while (< i (len e))
      (set! env (sv-env (get e i) env st))
      (set! i (+ i 1)))
    env))

(define (sv-loop e env st)
  (while (sv (get e 2) env st)
    (set! env (sv-env (get e 3) env st)))
  env)

; The callee's environment for a static call: every argument static.
(define (bind-static f e env st)
  (let ((env2 (table)) (i 1))
    (while (<= i (len (get f F-SLOTS)))
      (put! env2 (get (get f F-SLOTS) i) (sv (get e (+ i 2)) env st))
      (set! i (+ i 1)))
    env2))

; ---- residual code ----

; Residual code for any node: a static node's value lifted; a static global stays a global.
(define (sx e env st)
  (cond ((not (static? e)) (sd e env st))
        ((= (get e 1) "G") (get e 2))
        ((= (get e 1) "K") (lift-literal (get e 2)))
        (else (lift (sv e env st)))))

(define (sx-list e i env st)
  (let ((out (code-table)))
    (while (<= i (len e))
      (code-add! out (sx (get e i) env st))
      (set! i (+ i 1)))
    out))

(define (sd e env st)
  (let ((t (get e 1)))
    (cond ((= t "DV") (get env (get e 2)))
          ((= t "IFS") (if (sv (get e 2) env st) (sx (get e 3) env st) (sx (get e 4) env st)))
          ((= t "IFD") (sd-if e env st))
          ((= t "LETS")
           (let ((prev (get st "lets")) (cur (code-table)))
             (put! st "lets" cur)
             (let ((v (sv (get e 3) env st)))
               (flush-lets prev cur (sx (get e 4) (assoc env (get e 2) v) st) st))))
          ((= t "LETD") (sd-let e env st))
          ((= t "DOD") (sd-do e env st))
          ((= t "SETD") (code2 "set!" (get env (get e 2)) (sx (get e 3) env st)))
          ((= t "WHILES") (sd-unroll e env st))
          ((= t "WHILED") (sd-while e env st))
          (else (sd-call e t env st)))))

(define (sd-call e t env st)
  (cond ((= t "UNF") (sd-unfold e env st))
        ((= t "MEMO") (sd-memo e env st))
        ((= t "PD") (fold (get e 2) (sx-list e 3 env st) st))
        ((= t "DCALL") (typed-call (head (sx (get e 2) env st)) (sx-list e 3 env st) st))
        ((= t "FN") (sd-fn e env st))
        ((= t "FNC") (sd-fnc e env st))
        ((= t "GGET") (sd-gget e env st))
        ((= t "GSET") (code2 "set!" (sv (get e 2) env st) (sx (get e 3) env st)))
        (else (sd-logic e t env st))))

; Preserve the JS number formatter. Strings are already converted and
; boolean literals have fixed spellings. Other values may invoke guest code.
(define (typed-call f args st)
  (if (and (= (len args) 1) (or (= f "es-to-str") (= f "es-to-bool")))
      (let ((arg (get args 1)))
        (cond ((= f "es-to-bool") (if (= (kind arg) "boolean") arg (lead f args)))
              ((numeric-kind arg st) (lead "es-num-to-str" args))
              ((and (constant? arg) (= (kind (const-value arg)) "string")) arg)
              ((= (kind arg) "boolean") (code1 "quote" (if arg "true" "false")))
              (else (lead f args))))
      (lead f args)))

; A primitive over residual operands of known kinds is its typed operation: integer arithmetic on
; integers (int+ int- int*), and a division of numbers the float one (float/). Each gives the
; generic operation's value on those operands.
(define INT-HEADS (tag-set '("int+" "int-" "int*")))
(define INT-VARIANTS (record-of '("+" "int+" "-" "int-" "*" "int*")))
; Numeric facts follow immutable lets and typed results. Generic arithmetic can change
; representation, so only the typed heads establish a result kind.
(define (numeric-kind c st)
  (let ((k (kind c)))
    (cond ((number-kind? k) k)
          ((= k "string") (let ((fact (get (get st "facts") c))) (and (number-kind? fact) fact)))
          ((= k "table") (cond ((get INT-HEADS (get c 1)) "int")
                               ((= (get c 1) "float/") "float")
                               (else #f)))
          (else #f))))

(define (int-code? c st) (= (numeric-kind c st) "int"))

(define (typed-prim op args st)
  (cond ((and (= (len args) 2) (get INT-VARIANTS op) (int-code? (get args 1) st) (int-code? (get args 2) st))
         (lead (get INT-VARIANTS op) args))
        ((and (= op "/") (= (len args) 2) (numeric-kind (get args 1) st) (numeric-kind (get args 2) st))
         (lead "float/" args))
        ((and (or (= op "es-binop") (= op "es-assign-op")) (= (len args) 3) (constant? (get args 1)))
         (let ((token (const-value (get args 1))) (a (get args 2)) (b (get args 3)))
           (let ((sym (if (= op "es-assign-op") (get ASSIGN-BASE token) token)))
             (if (and sym (get NUM-OPS sym) (numeric-kind a st) (numeric-kind b st))
                 (code2 (numeric-head sym a b st) a b)
                 (lead op args)))))
        ((and (= op "es-to-numeric") (= (len args) 1) (numeric-kind (get args 1) st))
         (get args 1))
        ((and (= op "es-update-val") (= (len args) 2) (constant? (get args 1)) (int-code? (get args 2) st))
         (let ((u (const-value (get args 1))))
           (cond ((= u "++") (code2 "int+" (get args 2) 1))
                 ((= u "--") (code2 "int-" (get args 2) 1))
                 (else (lead op args)))))
        (else (lead op args))))

(define ASSIGN-BASE (record-of '("+=" "+" "-=" "-" "*=" "*" "/=" "/")))

; The runtime's operators on two numbers, and the VM operation each is on them (the runtime's
; es-add of numbers is `+`, es-lt of numbers `<`, es-strict-eq of numbers `=`, es-div of numbers
; the float division, `float/`; the int variants of + - * when both are integers). The residual
; then calls no runtime function: es-binop over a number operator is the VM operator of its kind.
(define NUM-OPS (record-of '("+" "+" "-" "-" "*" "*" "/" "float/"
                             "<" "<" "<=" "<=" ">" ">" ">=" ">="
                             "===" "=" "==" "=")))
(define (numeric-head sym a b st)
  (let ((iv (get INT-VARIANTS sym)))
    (if (and iv (int-code? a st) (int-code? b st)) iv (get NUM-OPS sym))))

(define (sd-logic e t env st)
  (cond ((= t "ANDS") (let ((a (sv (get e 2) env st))) (if a (sx (get e 3) env st) (lift a))))
        ((= t "ORS") (let ((a (sv (get e 2) env st))) (if a (lift a) (sx (get e 3) env st))))
        ((= t "ANDD")
         (let ((a (sx (get e 2) env st)))
           (if (constant? a)
               (if (const-value a) (sx (get e 3) env st) a)
               (code2 "and" a (sx (get e 3) env st)))))
        ((= t "ORD")
         (let ((a (sx (get e 2) env st)))
           (if (constant? a)
               (if (const-value a) a (sx (get e 3) env st))
               (code2 "or" a (sx (get e 3) env st)))))
        (else (sd-frame e t env st))))

(define (sd-frame e t env st)
  (cond ((= t "CELL") (sd-cell e env st))
        ((= t "CELLD") (sd-box (sx (get e 3) env st) (get e 2) (get e 4) env st))
        ((= t "STEALD") (sd-box (get env (get e 3)) (get e 2) (get e 4) env st))
        ((= t "STEAL") (sd-steal e env st))
        ((= t "CGET") (get (get env (get e 2)) 2))
        ((= t "CSET") (sd-cset (get (get env (get e 2)) 2) (sx (get e 3) env st) st))
        ((= t "ESC") (sd-escape e env st))
        ((= t "ESCD") (sd-run-escape e env st))
        ((= t "THROWD") (code2 "throw" (get env (get e 2)) (sx (get e 3) env st)))
        ((= t "THROWSD") (lead "call*" (lead "throw" (lead (get env (get e 2)) (sx-list e 3 env st)))))
        ((= t "FOR") (sd-for e env st))
        ((= t "THROW") (sd-throw e env st))
        (else (sd-values e t env st))))

; A let or unfolded argument retains its numeric kind for the binding’s lifetime.
(define (fresh-binding st assigned c)
  (let ((v (fresh st assigned)))
    (if (not assigned)
        (let ((k (numeric-kind c st))) (if k (put! (get st "facts") v k))))
    v))

; Keep the initializer in its original binding so its effects run once.
; After it returns, an immutable local can stand for a literal result of
; its final expression. Never duplicate an allocation or a quoted object.
(define (binding-value v c assigned)
  (cond (assigned v)
        ((and (constant? c) (liftable? (const-value c))) c)
        ((and (= (kind c) "table")
              (or (and (= (get c 1) "do") (> (len c) 1))
                  (and (= (get c 1) "let") (> (len c) 2))))
         (binding-value v (get c (len c)) #f))
        (else v)))

; ("LETD" slot init body assigned): an atom stands for the variable when it may.
(define (sd-let e env st)
  (let ((c (sx (get e 3) env st)))
    (if (and (not (get e 5)) (atom? c st))
        (sx (get e 4) (assoc env (get e 2) c) st)
        (let ((v (fresh-binding st (get e 5) c)))
          (let ((body (sx (get e 4) (assoc env (get e 2) (binding-value v c (get e 5))) st)))
            (if (and (constant? body) (discardable? c)) body
                (code2 "let" (code0 (code v c)) body)))))))

; A static part runs for its effect; a dynamic part is residual, a nested do's parts and a static
; test's branch its own, and a constant left out where its value is unused. The environment after
; the part.
(define (push-part out p env st)
  (cond ((static? p) (sv-env p env st))
        ((= (get p 1) "DOD") (push-parts out p 0 env st))
        ((= (get p 1) "IFS") (if (sv (get p 2) env st) (push-part out (get p 3) env st) (push-part out (get p 4) env st)))
        (else (push-residual out (sd p env st)) env)))

; The parts of do node e but its last `drop` pushed in order: the environment after them.
(define (push-parts out e drop env st)
  (let ((i 2))
    (while (<= i (- (len e) drop))
      (set! env (push-part out (get e i) env st))
      (set! i (+ i 1)))
    env))

(define (push-residual out c)
  (cond ((constant? c) nil)
        ((and (= (kind c) "table") (= (get c 1) "do"))
         (let ((i 2))
           (while (<= i (len c))
             (push-residual out (get c i))
             (set! i (+ i 1)))))
        (else (code-add! out c))))

; Avoid set! env for dynamic prefixes so arity raising can split tuple components.
(define (simple-dynamic? p)
  (and (not (static? p)) (not (= (get p 1) "DOD")) (not (= (get p 1) "IFS"))))

(define (simple-prefix? e)
  (let ((i 2) (n (len e)) (simple #t))
    (while (and (< i n) simple)
      (set! simple (simple-dynamic? (get e i)))
      (set! i (+ i 1)))
    simple))

(define (sd-do e env st)
  (let ((out (code0 "do")))
    (if (simple-prefix? e)
        (let ((i 2) (n (len e)))
          (while (< i n)
            (push-residual out (sd (get e i) env st))
            (set! i (+ i 1)))
          (code-add! out (sx (get e n) env st)))
        (code-add! out (sx (get e (len e)) (push-parts out e 1 env st) st)))
    (if (= (len out) 2) (get out 2) out)))

; ("WHILES" test body): a static test, so the loop unrolls.
(define (sd-unroll e env st)
  (let ((out (code0 "do")))
    (while (sv (get e 2) env st)
      (set! env (push-part out (get e 3) env st)))
    out))

; Loop depth belongs to the body alone. Siblings see their original context.
(define (loop-context st) (assoc st "wd" (+ (get st "wd") 1)))

(define (sd-while e env st)
  (let ((c (sx (get e 2) env st)))
    (code2 "while" c (sx (get e 3) env (loop-context st)))))

; ("FOR" slot start limit step body): the loop variable a fresh residual variable.
(define (sd-for e env st)
  (let ((h (tuple4 (fresh st #f) (sx (get e 3) env st) (sx (get e 4) env st) (sx (get e 5) env st))))
    (if (and (not (get e 7)) (int-code? (get h 2) st) (int-code? (get h 4) st)) (put! (get st "facts") (get h 1) "int"))
    (code2 "for" h (sx (get e 6) (assoc env (get e 2) (get h 1)) (loop-context st)))))

; ---- calls ----

; ("UNF" f args...): the call unfolded. A dynamic argument is let-bound, or substituted when an
; atom may stand for its parameter.
; A call with every argument static binds nothing.
(define (sd-unfold e env st)
  (let ((f (get e 2)))
    (if (any-dyn? (get f F-DYN))
        (unfold-binding f e env st)
        (sx (get f F-BODY) (bind-static f e env st) st))))

(define (any-dyn? flags)
  (let ((d #f) (i 1))
    (while (<= i (len flags))
      (if (get flags i) (set! d #t))
      (set! i (+ i 1)))
    d))

(define (unfold-binding f e env st)
  (let ((env2 (table)) (binds (code-table)) (i 1))
    (while (<= i (len (get f F-SLOTS)))
      (bind-arg f i (get e (+ i 2)) env env2 binds st)
      (set! i (+ i 1)))
    (wrap-let binds (sx (get f F-BODY) env2 st) st)))

; Argument i bound in env2, the callee's environment being made.
(define (bind-arg f i a env env2 binds st)
  (let ((slot (get (get f F-SLOTS) i)))
    (if (get (get f F-DYN) i)
        (let ((c (sx a env st)))
          (if (and (not (get (get f F-ASSIGNED) i)) (atom? c st))
              (put! env2 slot c)
              (let ((v (fresh-binding st (get (get f F-ASSIGNED) i) c)))
                (code-add! binds (code v c))
                (put! env2 slot (binding-value v c (get (get f F-ASSIGNED) i))))))
        (put! env2 slot (sv a env st)))))

; ("MEMO" f args...): a call of f specialized to its static arguments, the program point
; (f, static values) memoized in the seen list.
; A static nil in a memo key: a list holds no nil (its length would end there), so nil is this
; record, named by its own id like a two-level node (point.rs).
(define NIL-KEY (record-of '("id" "nil%")))
(define (static-key v) (if (= v nil) NIL-KEY v))
(define (static-of-key v) (if (= v NIL-KEY) nil v))

(define (sd-memo e env st)
  (let ((f (get e 2)) (key (table)) (args (code-table)) (i 1) (prev (get st "lets")) (cur (code-table)))
    (put! st "lets" cur)
    (while (<= i (len (get f F-SLOTS)))
      (if (get (get f F-DYN) i)
          (code-add! args (sx (get e (+ i 2)) env st))
          (push key (static-key (sv (get e (+ i 2)) env st))))
      (set! i (+ i 1)))
    (let ((p (memo-point (get f F-NAME) key (get st "prefix"))))
      (push (get st "pending") p)
      (flush-lets prev cur (lead (get p 3) args) st))))

; ---- escapes (functions and cells: mix-cells.qc) ----


; ("ESC" kind slot body): kind "ret" (the body of a function), "brk" (around a while) or "jmp" (a
; region a throw leaves). An escape is (kind fnd wd label result): a throw to it is a return, a break
; when it wraps the innermost loop, else a goto to the label after its region, made at first use.
; A break that carries a value (any but the nil of a Lua break) stores it in the region's result, a
; variable made at first use, and goes to the label: the region then yields the value it carries, or
; the value its body leaves when it completes.
(define ESC-LABEL 4)
(define ESC-RESULT 5)

(define (sd-escape e env st)
  (let ((k (list (get e 2) (get st "fnd") (+ (get st "wd") 1))))
    (let ((body (sx (get e 4) (assoc env (get e 3) k) st)))
      (let ((lbl (get k ESC-LABEL)) (r (get k ESC-RESULT)))
        (cond (r (code2 "let" (code0 (code r 0)) (code3 "do" (code2 "set!" r body) (code1 "label" lbl) r)))
              (lbl (code2 "do" body (code1 "label" lbl)))
              (else body))))))

; The escape's slot i (its label, or its result variable), made at first use: the label first.
(define (esc-slot k i mut st)
  (if (not (get k i)) (put! k i (fresh st mut)))
  (get k i))

; ("ESCD" kind slot body): a run-time escape (mixrt.rs): (with-return (fn (k) body)), its body a
; residual function of its own.
(define ESCAPE-MAKERS (record-of '("ret" "with-return" "brk" "with-break" "jmp" "with-goto")))

(define (sd-run-escape e env st)
  (let ((k (fresh st #f)) (params (code-table)))
    (code-add! params k)
    (code1 (get ESCAPE-MAKERS (get e 2)) (fn-residual params (get e 4) (assoc env (get e 3) k) st))))

(define (sd-throw e env st)
  (let ((k (get env (get e 2))) (v (get e 3)))
    (if (not (= (get k 2) (get st "fnd"))) (fail "mix: an escape crosses a function"))
    (cond ((= (get k 1) "ret") (code1 "return" (sx v env st)))
          ((and (= (get k 1) "brk") (not (= (get v 2) nil)))
           (let ((lbl (esc-slot k ESC-LABEL #f st)))
             (let ((r (esc-slot k ESC-RESULT #t st)))
               (code2 "do" (code2 "set!" r (sx v env st)) (code1 "goto" lbl)))))
          ((and (= (get k 1) "brk") (= (get k 3) (get st "wd"))) (code0 "break"))
          (else (code1 "goto" (esc-slot k ESC-LABEL #f st))))))

; ---- the specializer ----

; Function f specialized to the static values `key`: the residual definition `name`, a region of
; its own (no guard's fact reaches it).
(define (spec-def f key name st)
  (let ((env (table)) (params (code-table)) (i 1) (k 0))
    (while (<= i (len (get f F-SLOTS)))
      (if (get (get f F-DYN) i)
          (let ((v (fresh st (get (get f F-ASSIGNED) i))))
            (code-add! params v)
            (put! env (get (get f F-SLOTS) i) v))
          (do (set! k (+ k 1))
              (put! env (get (get f F-SLOTS) i) (static-of-key (get key k)))))
      (set! i (+ i 1)))
    (let ((raw (sx (get f F-BODY) env st)) (names (get st "names")) (lets (get st "lets")))
      (let ((body (wrap-lets lets raw)))
        (if (> (len names) 1)
            (code3 "define" (prepend name params) body names)
            (code2 "define" (prepend name params) body))))))

; Residual variable v, made before its name was known, named for messages: "x%7" for a variable
; the source calls x. The definition's fourth item (names v x%7 ...) renames its variables as
; residual.rs reads it, and the printer leaves it out.
(define (name-var v name st)
  (if name
      (do (code-add! (get st "names") v)
          (code-add! (get st "names") (.. name v)))))
