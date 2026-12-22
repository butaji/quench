; JavaScript's eval and the dynamic function constructors, on js.qc's scopes. The source text is parsed by the
; JS front end (PARSE, bound by the run) and its statements are compiled at run time against a static scope:
; the call site's for a direct eval, the global scope for an indirect eval and for Function.
; Direct eval: a function (or arrow) that calls eval has a var object (class evalvars) in its scope,
; after its own names and before the names outside it (js.qc's cfn). A sloppy eval's var and function
; declarations go to the nearest var object, or to the global object at the top level: a binding the
; scope already has is reused. An eval's let, const and class, and in strict code its vars too, are a
; frame of its own. Its completion value is the %cv slot, written by the expression statements at the top
; level, in blocks and in if statements (loops and switch do not write it: a limit of this section).

; ---- parsing: the tree's statements, or a SyntaxError for the text
(define (parse-script src goal)
  (let ((t (PARSE src "eval" goal)))
    (if (if (%eq? (%kind t) (quote list)) (%eq? (%car t) (quote error)) #f)
        (throw-syntax (%cdr t))
        (kid t 1))))
; the goal of a direct eval in the scope sc: strict code, new.target inside a function, and the private names in scope
(define (eval-goal sc)
  (let ((h (eval-home sc)))
    (list (quote eval) (if (strict? sc) 1 0) (if (%lt (slot-index (quote %nt) sc 0) 0) 0 1) (home-sp? h) (home-sc? h) (home-noargs? h) (eval-priv-names sc))))
; the home marker of the nearest non-arrow function (each one's scope starts with its marker; arrows add none)
(define (eval-home sc)
  (cond ((%null? sc) #f) ((home-mark? (sc-name (%car sc))) (sc-name (%car sc))) (else (eval-home (%cdr sc)))))
(define (home-mark? n) (case n ((%home-method %home-ctor %home-dctor %home-field %home-none) #t) (else #f)))
(define (home-sp? h) (case h ((%home-method %home-ctor %home-dctor %home-field) 1) (else 0)))
(define (home-sc? h) (if (%eq? h (quote %home-dctor)) 1 0))
(define (home-noargs? h) (if (%eq? h (quote %home-field)) 1 0))
(define (eval-priv-names sc)
  (if (%null? sc) (quote ())
      (let ((r (eval-priv-names (%cdr sc))) (n (sc-name (%car sc))))
        (if (priv-sym? n) (%cons n r) r))))
(define (priv-sym? s) (%eq? (%symbyte s 0) 35))

; ---- the entry points
; eval(v) called in the scope sc of the frame env (a direct eval, parsed with goal); a non-string is the value itself
(define (direct-eval-value v goal sc env)
  (if (str? v) (eval-script (parse-script v goal) sc env) v))
(define (indirect-eval-value v) (direct-eval-value v (quote script) (quote ()) (quote ())))
(define (direct-eval-node? n)
  (if (str-node? (%car n)) (if (%eq? (tag n) (quote Call)) (ident? (kid n 1) (quote eval)) #f) #f))
(define (has-direct-eval? body) (tree-any? direct-eval-node? (list1 body)))
(define (evalvars-mark) (%cons (quote %evalvars) (quote with)))
(define (evalvars-new) (mkobj NULL (quote evalvars) (quote ())))

; ---- the declarations of a script: its var names (var and function) and its lexical names (name . kind)
(define (eval-vars ss) (uniq (app (var-names ss) (map sc-name (keep (fn (d) (not (pair? d))) (lexical-decls ss))))))
(define (eval-lex ss) (keep pair? (lexical-decls ss)))
(define (lex-clash? vars lex)
  (if (%null? vars) #f (if (mem? (%car vars) (map sc-name lex)) #t (lex-clash? (%cdr vars) lex))))

; eval code in the scope sc of the frame env: its frame holds %cv, its lexical names (and in strict code its
; vars); sloppy vars are declared first, in the scope the call site is in
(define (eval-script ss sc env)
  (let* ((sc1 (strict-sc ss sc)) (vars (eval-vars ss)) (lex (eval-lex ss)) (strict (strict? sc1)) (annex (if (strict? sc1) (quote ()) (eval-annex ss sc lex vars))))
    (begin
      (if (lex-clash? vars lex) (throw-syntax (quote redeclaration-in-eval)) 0)
      (if strict 0 (eval-global-check vars sc))
      (if (if strict #f (if (%null? vars) #f (in-params? sc))) (throw-syntax (quote var-in-parameter-eval)) 0)
      (if strict 0 (begin (declare-eval-vars vars sc env) (declare-eval-vars annex sc env)))
      (eval-frame ss sc1 (%cons (quote %cv) (if strict (app vars lex) lex)) env))))
(define (eval-frame ss sc names env)
  (let* ((sc2 (%cons (eval-mark) (bind-names names sc))) (run (ecstmts (hoist-first ss) sc2)) (cv (cx-var (quote %cv) sc2)))
    (let ((env2 (push-locals (map sc-kind names) env)))
      (begin (run env2) (cv env2)))))

; whether the call site is in a function's parameter expressions (before its var object)
(define (in-params? sc)
  (cond ((%null? sc) #f) ((%eq? (sc-name (%car sc)) (quote %evalvars)) #f)
        ((if (meta? (%car sc)) (%eq? (sc-name (%car sc)) (quote %params)) #f) #t)
        (else (in-params? (%cdr sc)))))
; ---- EvalDeclarationInstantiation for sloppy code: a var name is a binding the scope already has (a local
; before the var object), else is made in the nearest var object, or on the global object
(define (declare-eval-vars ns sc env)
  (if (%null? ns) 0 (begin (declare-eval-var (%car ns) sc env) (declare-eval-vars (%cdr ns) sc env))))
; the lexical names of the scripts run so far: a global var of the same name cannot be declared
(define (note-global-lex lex) (%store GLOBAL-LEX 0 (app (map sc-name lex) (%load GLOBAL-LEX 0))))
(define (eval-global-check ns sc)
  (if (%null? ns) 0 (begin (global-name-check (%car ns) sc) (eval-global-check (%cdr ns) sc))))
(define (global-name-check n sc)
  (if (%eq? (var-home n sc 0) (quote global))
      (cond ((mem? n (%load GLOBAL-LEX 0)) (throw-syntax (quote redeclaration-in-eval)))
            ((if (js-has G n) #f (not (is-extensible G))) (throw-type (quote cannot-declare-global-var)))
            (else 0))
      0))
(define (declare-eval-var n sc env)
  (let ((h (var-home n sc 0)))
    (cond ((%eq? h (quote lex)) (throw-syntax (quote redeclaration-in-eval)))
          ((%eq? h (quote local)) 0)
          ((%eq? h (quote global)) (if (js-has G n) 0 (def-data G n (quote ()) 7)))
          (else (let ((o (%load (kid env (%cdr h)) 0))) (if (has-own? o n) 0 (def-data o n (quote ()) 7)))))))
; where a var name lives from the scope sc: (vars . index) at the var object, local, lex (a let before it),
; or global; fname bindings are skipped
(define (var-home n sc i)
  (cond ((%null? sc) (quote global))
        ((meta? (%car sc)) (var-home n (%cdr sc) i))
        ((%eq? (sc-name (%car sc)) (quote %evalvars)) (%cons (quote vars) i))
        ((if (%eq? (sc-name (%car sc)) n) (%eq? (sc-kind (%car sc)) (quote fname)) #f) (var-home n (%cdr sc) (%add i 1)))
        ((%eq? (sc-name (%car sc)) n) (if (tdz-kind? (sc-kind (%car sc))) (quote lex) (quote local)))
        (else (var-home n (%cdr sc) (%add i 1)))))

; ---- completion values: the statements of eval code store expression values in %cv
(define (ecstmts ss sc) (if (%null? ss) (fn (env) NORMAL) (cs-seq (ecstmt (%car ss) sc) (ecstmts (%cdr ss) sc))))
(define (ecstmt s sc)
  (let ((t (tag s)))
    (cond ((%eq? t (quote ExprStmt)) (let ((w (cx-init (quote %cv) sc)) (c (cx (kid s 1) sc))) (fn (env) (begin (w env (c env)) NORMAL))))
          ((%eq? t (quote If)) (ecif s sc))
          ((%eq? t (quote Block)) (ecblock (kid s 1) sc))
          (else (cstmt s sc)))))
; an if statement's completion is undefined unless its branch gives a value
(define (ecif s sc)
  (let ((w (cx-init (quote %cv) sc)) (t (cx (kid s 1) sc)) (a (ecstmt-opt (kid s 2) sc)) (b (ecstmt-opt (kid-or s 3) sc)))
    (fn (env) (begin (w env (quote ())) (if (truthy? (t env)) (a env) (b env))))))
(define (ecstmt-opt s sc) (if (%null? s) (fn (env) NORMAL) (if (is-fn s) (ecblock (list1 s) sc) (ecstmt s sc))))
(define (ecblock ss sc)
  (let ((ns (lexical-decls ss)))
    (if (%null? ns) (ecstmts (hoist-first ss) sc)
        (let ((run (ecstmts (hoist-block ss ss sc) (bind-names (block-binds ns) sc))) (kinds (map sc-kind (block-binds ns))))
          (fn (env) (run (push-locals kinds env)))))))

; ---- Function, GeneratorFunction, AsyncFunction and AsyncGeneratorFunction: the source
; "kw(P1,P2\n) {\nBODY\n}" as one function expression, compiled at the global scope
(define (dynamic-function args kw)
  (let* ((n (len args))
         (ps (if (%eq? n 0) (quote ()) (map to-string (butlast args))))
         (body (if (%eq? n 0) EMPTY (to-string (nth args (%sub n 1))))))
    (dynamic-fn-of (%symcat "(" (%symcat kw (%symcat "(" (%symcat (csv-text ps) (%symcat "\n) {\n" (%symcat body "\n})")))))))))
(define (dynamic-fn-of src)
  (let ((ss (parse-script src (quote script))))
    (if (if (%eq? (len ss) 1) (%eq? (tag (%car ss)) (quote ExprStmt)) #f)
        (if (%eq? (tag (kid (%car ss) 1)) (quote FuncExpr))
            ((cx-named (kid (%car ss) 1) (quote anonymous) (quote ())) (quote ()))
            (throw-syntax (quote invalid-function-source)))
        (throw-syntax (quote invalid-function-source)))))
(define (csv-text xs)
  (if (%null? xs) EMPTY (if (%null? (%cdr xs)) (%car xs) (%symcat (%symcat (%car xs) (%symbytes (quote (44)))) (csv-text (%cdr xs))))))
(define (install-dynamic-ctors)
  (begin (dyn-ctor GENFUNCP (quote GeneratorFunction) "function*")
         (dyn-ctor AGENFUNCP (quote AsyncGeneratorFunction) "async function*")
         (dyn-ctor ASYNCFUNCP (quote AsyncFunction) "async function")))
(define (dyn-ctor proto name kw)
  (let ((f (native-ctor name 1 (fn (this args nt) (dynamic-function args kw)))))
    (begin (def-data f (quote prototype) proto 0) (def-data proto (quote constructor) f 4))))
