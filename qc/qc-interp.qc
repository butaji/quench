; qc-interp.qc: QuenchCode's definition, an interpreter in mix's subject language over
; interp-core.qc (loaded first), which holds what QuenchCode shares with Lua. Its entry, (qi-run
; prog), runs program data (the forms as qc-read makes them) and gives the last form's value.
; Specialized to a program, it is that program again (the first projection): each guest form is
; the subject form doing its work, so the residual has the guest's own shape.

(define STRUCTURAL '("qi-ev" "qi-form" "qi-body" "qi-let" "qi-cond" "qi-logic" "qi-special" "qi-prim"
                     "qi-list" "qi-concat" "qi-define-or-exit" "qi-while" "qi-for" "qi-fn" "qi-return" "qi-return-values" "qi-list*"
                     "qi-let-values" "qi-set-values" "qi-forin" "qi-forin-body" "qi-va-view" "ic-ev" "ic-body"
                     "qi-cells" "qi-inits"))

; Check every syntax walk against the same binding-time contract as JS and Lua.
; Names, forms, indices and lexical layout are static. Iterator values,
; argument cells, function values and return escapes can be dynamic.
(define BT-SIGS
  '(("qi-run" S)
    ("qi-ev" S S)
    ("qi-body" S S S)
    ("qi-form" S S)
    ("qi-has?" S S S)
    ("qi-va-view" S S S)
    ("qi-special" S S S)
    ("qi-for" S S)
    ("qi-while" S S)
    ("qi-fn" S S S S)
    ("qi-return" D S S)
    ("qi-return-values" D S S)
    ("qi-list*" S S)
    ("qi-let-values" S S S)
    ("qi-set-values" S S S)
    ("qi-forin" S S)
    ("qi-forin-body" S S D D D S)
    ("qi-define-or-exit" S S S)
    ("qi-cond" S S S)
    ("qi-logic" S S S S)
    ("qi-let" S S S S)
    ("qi-letrec" S S)
    ("qi-cells" S S S)
    ("qi-inits" S S S)
    ("qi-prim" S S S)
    ("qi-list" S S)
    ("qi-concat" S S)
    ("ic-ev" S S)
    ("ic-body" S S)
    ("ic-lookup" S S)
    ("ic-var" S S)
    ("ic-set" S D S)
    ("ic-fn" S S S S)
    ("ic-fn-va" S S S S)
    ("ic-params" S S S)
    ("ic-bind" S D S S)
    ("ic-vals" S S S)
    ("ic-vals*" S S S)
    ("ic-call" D S S S)
    ("ic-call*" D S S S)))

(define (ic-ev e env) (qi-ev e env))
; A function's body, where (return e) leaves it with e: an escape only when the body returns, so
; a guest tail call stays one.
(define (ic-body body env)
  (if (qi-has? body 3 QI-RETURNS)
      (with-return (fn (k) (qi-body body 3 (list "%return" k env))))
      (qi-body body 3 env)))

; Whether a form headed by one of `heads` (a tag table) occurs in e[i..] (quoted data aside): one
; walk, each item once.
(define (qi-has? e i heads)
  (and (<= i (len e))
       (or (let ((x (get e i)))
             (and (= (kind x) "table") (not (= (get x 1) "quote")) (or (get heads (get x 1)) (qi-has? x 1 heads))))
           (qi-has? e (+ i 1) heads))))
(define (ic-mut? name env) #t)

(define (qi-ev e env)
  (cond ((= (kind e) "table") (qi-form e env))
        ((= e "nil") nil)
        ((= (kind e) "string") (ic-var e env))
        (else e)))

; The forms e[i..] in order: the last one's value.
(define (qi-body e i env)
  (cond ((> i (len e)) nil)
        ((= i (len e)) (qi-ev (get e i) env))
        (else (qi-ev (get e i) env) (qi-body e (+ i 1) env))))

(define (qi-form e env)
  (let ((h (get e 1)))
    (cond ((= h "...") (let ((va (ic-lookup env "..."))) (va-all va)))
          ((and (= (kind h) "string") (get QI-VA h) (not (ic-lookup env h))) (qi-va-view h e env))
          ((and (= (kind h) "string") (get QI-SPECIAL h) (not (ic-lookup env h))) (qi-special h e env))
          ((and (= (kind h) "string") (get QI-PRIMS h) (not (ic-lookup env h))) (qi-prim h e env))
          (else (ic-call (qi-ev h env) e 2 env)))))

(define (qi-tags-loop names i tags)
  (if (> i (len names)) tags
      (qi-tags-loop names (+ i 1) (assoc tags (get names i) #t))))
(define (qi-tags names) (qi-tags-loop names 1 (table)))

(define QI-SPECIAL (qi-tags '("quote" "if" "cond" "and" "or" "do" "let" "set!" "while" "define" "fn"
                              "return" "break" "for" "send" "call*" "return*" "list*" "let-values"
                              "set-values!" "forin" "letrec*")))
(define QI-PRIMS (qi-tags '("+" "-" "*" "/" "//" "%" "^" "&" "|" "~" "<<" ">>" "=" "<" "<=" ">" ">="
                            "not" "len" "get" "put!" ".." "list" "table" "int+" "int-" "int*" "float/")))

(define QI-RETURNS (qi-tags '("return" "return*")))
(define QI-BREAK (qi-tags '("break")))

; The views of the varargs: (nargs), (get-va i) and (va-from i), i 0-based.
(define QI-VA (qi-tags '("nargs" "get-va" "va-from")))

(define (qi-va-view h e env)
  (let ((va (ic-lookup env "...")))
    (cond ((= h "nargs") (va-count va))
          ((= h "get-va") (va-get va (qi-ev (get e 2) env)))
          (else (va-rest va (qi-ev (get e 2) env))))))

(define (qi-special h e env)
  (cond ((= h "quote") (get e 2))
        ((= h "if") (if (qi-ev (get e 2) env) (qi-ev (get e 3) env) (qi-body e 4 env)))
        ((= h "cond") (qi-cond e 2 env))
        ((= h "and") (qi-logic #t e 2 env))
        ((= h "or") (qi-logic #f e 2 env))
        ((= h "do") (qi-body e 2 env))
        ((= h "let") (qi-let (get e 2) 1 e env))
        ((= h "letrec*") (qi-letrec e env))
        ((= h "set!") (ic-set (get e 2) (qi-ev (get e 3) env) env))
        ((= h "while") (qi-while e env))
        (else (qi-define-or-exit h e env))))

; (for (x start limit [step]) body...): Lua's numeric for, x a fresh cell each round.
(define (qi-for e env)
  (let ((h (get e 2)))
    (with-break
      (fn (k)
        (for (x (qi-ev (get h 2) env) (qi-ev (get h 3) env) (if (= (len h) 4) (qi-ev (get h 4) env) 1))
          (let ((c (cell x (get h 1)))) (qi-body e 3 (list (get h 1) c (list "%break" k env)))))))))

(define (qi-while e env)
  (if (qi-has? e 3 QI-BREAK)
      (with-break (fn (k) (while (qi-ev (get e 2) env) (qi-body e 3 (list "%break" k env)))))
      (while (qi-ev (get e 2) env) (qi-body e 3 env))))

; A function of parameters ps[i..], a vararg one when the last is "...".
(define (qi-fn ps i e env)
  (if (and (>= (len ps) i) (= (get ps (len ps)) "...")) (ic-fn-va ps i e env) (ic-fn ps i e env)))

; (return), (return e) and (return a b ...): no value, e's (all of a call's), exactly those.
(define (qi-return k e env)
  (cond ((= (len e) 1) (call* throw k))
        ((= (len e) 2) (throw k (qi-ev (get e 2) env)))
        (else (qi-return-values k e env))))

; (return* a... e): the a's one value each, then all of e's.
(define (qi-return-values k e env) (call* throw k (ic-vals* e 2 env)))

(define (qi-list* e env) (call* list%of (ic-vals* e 2 env)))

; (let-values ((names...) x) body...): each name a cell of one of x's values.
(define (qi-let-values b e env)
  (let ((ns (get b 1)) (x (get b 2)))
    (cond ((= (len ns) 1)
           (let-values ((x1) (qi-ev x env))
             (let ((c1 (cell x1 (get ns 1)))) (qi-body e 3 (list (get ns 1) c1 env)))))
          ((= (len ns) 2)
           (let-values ((x1 x2) (qi-ev x env))
             (let ((c1 (cell x1 (get ns 1))) (c2 (cell x2 (get ns 2))))
               (qi-body e 3 (list (get ns 2) c2 (list (get ns 1) c1 env))))))
          ((= (len ns) 3)
           (let-values ((x1 x2 x3) (qi-ev x env))
             (let ((c1 (cell x1 (get ns 1))) (c2 (cell x2 (get ns 2))) (c3 (cell x3 (get ns 3))))
               (qi-body e 3 (list (get ns 3) c3 (list (get ns 2) c2 (list (get ns 1) c1 env)))))))
          (else (fail "qi: a let-values of more than three names")))))

(define (qi-set-values ns x env)
  (cond ((= (len ns) 1) (let-values ((x1) (qi-ev x env)) (ic-set (get ns 1) x1 env)))
        ((= (len ns) 2) (let-values ((x1 x2) (qi-ev x env))
                          (ic-set (get ns 1) x1 env) (ic-set (get ns 2) x2 env)))
        ((= (len ns) 3) (let-values ((x1 x2 x3) (qi-ev x env))
                          (ic-set (get ns 1) x1 env) (ic-set (get ns 2) x2 env) (ic-set (get ns 3) x3 env)))
        (else (fail "qi: a set-values! of more than three names")))
  nil)

; (forin (names...) (f [s [ctl]]) body...): Lua's generic for, each name a fresh cell each round.
(define (qi-forin e env)
  (let ((t (get e 3)))
    (with-break (fn (k) (qi-forin-body (get e 2) e (qi-ev (get t 1) env) (qi-ev (get t 2) env) (qi-ev (get t 3) env)
                                       (list "%break" k env))))))

(define (qi-forin-body ns e f st ctl env)
  (cond ((= (len ns) 1) (forin (x1) (f st ctl)
                          (let ((c1 (cell x1 (get ns 1)))) (qi-body e 4 (list (get ns 1) c1 env)))))
        ((= (len ns) 2) (forin (x1 x2) (f st ctl)
                          (let ((c1 (cell x1 (get ns 1))) (c2 (cell x2 (get ns 2))))
                            (qi-body e 4 (list (get ns 2) c2 (list (get ns 1) c1 env))))))
        ((= (len ns) 3) (forin (x1 x2 x3) (f st ctl)
                          (let ((c1 (cell x1 (get ns 1))) (c2 (cell x2 (get ns 2))) (c3 (cell x3 (get ns 3))))
                            (qi-body e 4 (list (get ns 3) c3 (list (get ns 2) c2 (list (get ns 1) c1 env)))))))
        (else (fail "qi: a forin of more than three names"))))

; The escapes: an environment entry "%return" (a function's) or "%break" (a loop's), which no
; guest name can shadow.
(define (qi-define-or-exit h e env)
  (cond ((= h "return") (let ((k (ic-lookup env "%return"))) (qi-return k e env)))
        ((= h "break") (let ((k (ic-lookup env "%break"))) (throw k nil)))
        ((= h "for") (qi-for e env))
        ((= h "forin") (qi-forin e env))
        ((= h "call*") (ic-call* (qi-ev (get e 2) env) e 3 env))
        ((= h "list*") (qi-list* e env))
        ((= h "return*") (let ((k (ic-lookup env "%return"))) (qi-return-values k e env)))
        ((= h "let-values") (qi-let-values (get e 2) e env))
        ((= h "set-values!") (qi-set-values (get e 2) (get e 3) env))
        ((= h "send") (ic-method (qi-ev (get e 2) env) (get (get e 3) 2) e 4 env))
        ((= h "fn") (qi-fn (get e 2) 1 e env))
        ((= (kind (get e 2)) "table") (global-set! (get (get e 2) 1) (qi-fn (get e 2) 2 e env)))
        (else (global-set! (get e 2) (qi-ev (get e 3) env)))))

(define (qi-cond e i env)
  (cond ((> i (len e)) nil)
        ((= (get (get e i) 1) "else") (qi-body (get e i) 2 env))
        (else (if (qi-ev (get (get e i) 1) env) (qi-body (get e i) 2 env) (qi-cond e (+ i 1) env)))))

(define (qi-logic all e i env)
  (cond ((> i (len e)) all)
        ((= i (len e)) (qi-ev (get e i) env))
        (all (and (qi-ev (get e i) env) (qi-logic all e (+ i 1) env)))
        (else (or (qi-ev (get e i) env) (qi-logic all e (+ i 1) env)))))

; Sequential bindings: each a new cell.
(define (qi-let bs i e env)
  (if (> i (len bs))
      (qi-body e 3 env)
      (let ((c (cell (qi-ev (get (get bs i) 2) env) (get (get bs i) 1))))
        (qi-let bs (+ i 1) e (list (get (get bs i) 1) c env)))))

; (letrec* ((x e)...) body...): a cell per name, nil until its init runs; each init sees every cell.
(define (qi-letrec e env) (qi-cells e 1 env))

(define (qi-cells e i env)
  (let ((bs (get e 2)))
    (if (> i (len bs))
        (do (qi-inits bs 1 env) (qi-body e 3 env))
        (let ((unset nil) (c (cell unset (get (get bs i) 1))))
          (qi-cells e (+ i 1) (list (get (get bs i) 1) c env))))))

(define (qi-inits bs i env)
  (if (> i (len bs))
      nil
      (let ((c (ic-lookup env (get (get bs i) 1))))
        (cell-set! c (qi-ev (get (get bs i) 2) env))
        (qi-inits bs (+ i 1) env))))

(define (qi-prim op e env)
  (let ((n (- (len e) 1)))
    (cond ((= op "list") (qi-list e env))
          ((= op "table") (table))
          ((= op "put!") (put! (ic-ev (get e 2) env) (ic-ev (get e 3) env) (ic-ev (get e 4) env)))
          ((= op "..") (qi-concat e env))
          ((= n 1) (ic-prim1 op (ic-ev (get e 2) env)))
          (else (ic-prim2 op (ic-ev (get e 2) env) (ic-ev (get e 3) env))))))

(define (qi-list e env) (call* list%of (ic-vals e 2 env)))

; (.. a b ...): one concatenation of all its operands.
(define (qi-concat e env) (call* concat%of (ic-vals e 2 env)))

; The program's forms in order: the last one's value.
(define (qi-run prog) (qi-body prog 1 nil))
