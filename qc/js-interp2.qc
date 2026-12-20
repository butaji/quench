;; legacy: mutates
; js-interp2.qc: the staged JS interpreter, stage 1 (the core), written to the binding-time rules of
; /home/user/js-staged-design.md over qc/interp-core.qc. Its entry is (jt-run script), which runs a
; script's AST; mix specializes (jt-run-program script) to a static program, and the residual is the
; program's first projection. Parallel to qc/js-interp.qc, which stays as it is.
;
; Stage 1 covers: literals, every operator except the private-name forms, var/let/const with static
; scope facts and TDZ, assignment, update and compound assignment, if/while/do/for (for-let with
; per-iteration bindings when a closure can observe them), break/continue and labels as escapes,
; functions, arrows, closures, calls, new, return, this and arguments, object and array literals,
; member get and set, try/catch/finally/throw, template strings, the conditional and logical
; operators, typeof/delete/in/instanceof, and the script's completion value. Not in stage 1 (each a
; static failure when reached): switch, for-in, for-of, classes, generators, async, with, optional
; chaining, destructuring, getters and setters in object literals, eval, and modules.
;
; The static facts come from pure walks of the AST (jt-assigned-walk, jt-vars, jt-uses?,
; jt-closure?, jt-strict?): they build lists, never tables. The environment's root entry carries
; the assigned names as its facts (ic-facts). Markers are entries whose key is a name with a
; prefix: "%tdz:x" (x is in its TDZ), "%init:x" (initialized from here on), "%const:x" (a constant),
; "%brk:L" and "%cont:L" (a labelled statement's escapes). No JS identifier can contain '%' or ':'.
;
; A statement returns its completion value, threaded as `last`. A loop's escapes carry the
; completion value they leave with, so the loop's value is the value of the escape that ends it.

(define STRUCTURAL
  '("ic-ev" "ic-body" "ic-mut?" "jt-add" "jt-add-target" "jt-anon-fn?" "jt-args" "jt-args-stage"
    "jt-arr" "jt-arr-elems" "jt-arrow-body" "jt-assign" "jt-assign-ident" "jt-assign-member" "jt-assign-plain"
    "jt-assigned-here" "jt-assigned-kids" "jt-assigned-walk" "jt-binary" "jt-block"
    "jt-body-run" "jt-break" "jt-call" "jt-catch-body" "jt-cell-read"
    "jt-closure-kids" "jt-closure?" "jt-const?" "jt-cont-env" "jt-continue" "jt-copy-iter"
    "jt-copy-names" "jt-decl-names" "jt-decl-set" "jt-decls" "jt-default" "jt-delete"
    "jt-dowhile" "jt-expr" "jt-expr-named" "jt-finally" "jt-find-kids" "jt-find?" "jt-fn-init"
    "jt-fn-length" "jt-fn-value" "jt-for" "jt-for-cells" "jt-for-copy" "jt-for-loop"
    "jt-for-plain" "jt-ident" "jt-if" "jt-init-marks" "jt-int-expr?" "jt-int-only-writes?" "jt-int-kids?" "jt-int-decl-marks" "jt-int-bin" "jt-int-op" "jt-int-cmp" "jt-invoke" "jt-invoke-this" "jt-iter" "jt-keep?"
    "jt-labeled" "jt-labeled-body" "jt-lex-cells" "jt-lex-marks" "jt-logical" "jt-make-args"
    "jt-mark" "jt-member" "jt-member-key" "jt-member?" "jt-mut?" "jt-name" "jt-named-fn-expr"
    "jt-neg" "jt-new" "jt-obj-props" "jt-object" "jt-opt-expr" "jt-param-has?" "jt-params-bind"
    "jt-prop-key" "jt-put-cell" "jt-put-name" "jt-run" "jt-run-program"
    "jt-scope-cells" "jt-scope-fns" "jt-scope-run" "jt-script-vars" "jt-seq" "jt-simple-leading" "jt-sloppy-this"
    "jt-stmt" "jt-stmt-env" "jt-stmts" "jt-strict?" "jt-tag" "jt-tdz?" "jt-test" "jt-this"
    "jt-tmpl" "jt-try" "jt-typeof" "jt-unary" "jt-update"
    "jt-uses-kids" "jt-uses?" "jt-var-cells" "jt-vars" "jt-vars-kids" "jt-while"
    "jt-esc-names" "jt-esc-kids" "jt-esc-name" "jt-esc-bound" "jt-labelled?" "jt-try-body" "jt-obj-scope" "jt-obj-has?"
    "jt-has-eval?" "jt-has-eval-kids" "jt-vars-obj" "jt-thunk" "jt-tf" "jt-tf-in" "jt-tf-env"
    "jt-tbody" "jt-fin-fail" "jt-leave-fin" "jt-leave" "jt-leave-st" "jt-disp" "jt-esc-throw"
    "jt-bool-node?" "jt-cmp-op?" "jt-truthy" "jt-escapes?" "jt-no-value?" "jt-silent?" "jt-decl-effect"))

; Binding-time declarations (checked by mix-bta.qc, never enforced; the convention of
; lua-interp.qc): S = must be static (AST, environment shape, names, indices, flags, label lists),
; D = may be dynamic (a run-time value, an escape, a continuation, a completion value, an accumulator).
(define BT-SIGS
  '(
  ("ic-body" S S)
  ("ic-ev" S S)
  ("ic-mut?" S S)
  ("jt-add" S S)
  ("jt-add-target" S S)
  ("jt-anon-fn?" S)
  ("jt-args" S S S D)
  ("jt-args-stage" S S S S D)
  ("jt-arr" S S)
  ("jt-arr-elems" D S S S)
  ("jt-arrow-body" S)
  ("jt-assign" S S S S)
  ("jt-assign-ident" S S S S)
  ("jt-assign-member" S S S S)
  ("jt-assign-plain" S S S S)
  ("jt-assigned-here" S S)
  ("jt-assigned-kids" S S S)
  ("jt-assigned-walk" S S)
  ("jt-binary" S S S S)
  ("jt-bool-node?" S)
  ("jt-cmp-op?" S)
  ("jt-truthy" S S)
  ("jt-escapes?" S)
  ("jt-no-value?" S)
  ("jt-silent?" S)
  ("jt-decl-effect" S S)
  ("jt-block" S S D D D D)
  ("jt-body-run" S S S)
  ("jt-break" S S D D)
  ("jt-call" S S)
  ("jt-catch-body" S S D D D D D)
  ("jt-cell-read" S S S)
  ("jt-closure-kids" S S)
  ("jt-closure?" S)
  ("jt-const?" S S)
  ("jt-cont-env" S D S)
  ("jt-continue" S S D D)
  ("jt-copy-args" D D D D)
  ("jt-copy-iter" S S S S D S S D S)
  ("jt-copy-names" S S S S S S D S S D S)
  ("jt-decl-names" S S S)
  ("jt-decl-set" S D S)
  ("jt-decls" S S S S)
  ("jt-default" D S S)
  ("jt-delete" S S)
  ("jt-dowhile" S S D D S)
  ("jt-expr" S S)
  ("jt-expr-named" S S S)
  ("jt-finally" S S D D D)
  ("jt-find-kids" S S S)
  ("jt-find?" S S)
  ("jt-fn-init" S S S)
  ("jt-fn-length" S S)
  ("jt-fn-value" S S D)
  ("jt-for" S S D D S)
  ("jt-for-cells" S S S S S D D S)
  ("jt-for-copy" S S S S D D S)
  ("jt-for-loop" S S S S D D S)
  ("jt-for-plain" S S D D S)
  ("jt-ident" S S)
  ("jt-if" S S D D D D)
  ("jt-init-marks" S S)
  ("jt-int-expr?" S S)
  ("jt-int-only-writes?" S S S)
  ("jt-int-kids?" S S S S)
  ("jt-int-decl-marks" S S S)
  ("jt-int-bin" S D D)
  ("jt-int-op" S)
  ("jt-int-cmp" S)
  ("jt-invoke" S S S S D D)
  ("jt-invoke-this" S S S S D D)
  ("jt-iter" S S D D S D)
  ("jt-keep?" S D)
  ("jt-labeled" S S S D D D D S)
  ("jt-labeled-body" S S D D D D S)
  ("jt-lex-cells" S S S S S S D D D D)
  ("jt-lex-marks" S S S)
  ("jt-logical" S S S S)
  ("jt-make-args" D)
  ("jt-mark" S D S)
  ("jt-member" S S)
  ("jt-member-key" S S)
  ("jt-member?" S S)
  ("jt-mut?" S S)
  ("jt-name" D)
  ("jt-named-fn-expr" S S)
  ("jt-neg" D)
  ("jt-new" S S)
  ("jt-obj-props" D S S S)
  ("jt-object" S S)
  ("jt-opt-expr" S S)
  ("jt-param-has?" S S S)
  ("jt-params-bind" S S D S S)
  ("jt-prop-key" D)
  ("jt-put-cell" S S D S)
  ("jt-put-name" S D S)
  ("jt-run" S)
  ("jt-run-program" S)
  ("jt-scope-cells" S S S S D D D D)
  ("jt-scope-fns" S S S S)
  ("jt-scope-run" S S S D D D D)
  ("jt-simple-leading" S S)
  ("jt-script-vars" S)
  ("jt-seq" S S S D)
  ("jt-sloppy-this" D)
  ("jt-stmt" S S D D D D)
  ("jt-stmt-env" S S)
  ("jt-stmts" S S S D D D D)
  ("jt-strict?" S S)
  ("jt-tag" S)
  ("jt-tdz?" S S)
  ("jt-test" S S)
  ("jt-this" S)
  ("jt-tmpl" S S S D)
  ("jt-try" S S D D D D)
  ("jt-typeof" S S)
  ("jt-unary" S S S)
  ("jt-update" S S S S)
  ("jt-uses-kids" S S S)
  ("jt-uses?" S S)
  ("jt-var-cells" S S S S D)
  ("jt-vars" S S)
  ("jt-vars-kids" S S S)
  ("jt-while" S S D D S)
  ("jt-esc-names" S S)
  ("jt-esc-kids" S S S)
  ("jt-esc-name" S S)
  ("jt-try-body" S S)
  ("jt-thunk" S S S D D D D D D)
  ("jt-tf" S S D D D D S S D D)
  ("jt-tf-in" S S D S D D D D S S D D)
  ("jt-tf-env" S D S)
  ("jt-tbody" S S S D D D D D)
  ("jt-fin-fail" S S D D D D)
  ("jt-leave-fin" S S S D D D D D)
  ("jt-leave" S S S D D D D D)
  ("jt-leave-st" S D D S D D D)
  ("jt-esc-bound" S S S)
  ("jt-obj-scope" S S)
  ("jt-obj-has?" D S)
  ("jt-has-eval?" S)
  ("jt-has-eval-kids" S S)
  ("jt-vars-obj" S)
  ("jt-labelled?" S)
  ("jt-disp" S D D S D D D)
  ("jt-esc-throw" S D S D D D)))

; ---- the hooks interp-core.qc calls, and the names the walker shares with it ----

(define (ic-ev e env) (jt-expr e env))
(define (ic-body body env) (jt-body-run (list) body env))
(define (ic-mut? name env) (jt-member? name (ic-facts env)))

(define JT-TDZ (table))
; The runtime's new-target stack (es-new-with-target keeps it; js-interp.qc defines it too, but not here).
(define JI-NT-STACK (table))
(define JT-FACTS "%js2-facts")
(define JT-EVAL "%js2-direct-eval")
(define JT-THIS "%js2-this")
(define JT-STRICT "%js2-strict")
; An object scope: a with statement's object (its cell holds the object). A name the object has
; resolves to its property before any binding outside the scope.
(define JT-WITH "%js2-with")
; A function's variable object when its body has a direct eval: the var declarations of eval go to it,
; and it is an object scope like a with's (jt-obj-scope).
(define JT-VARS "%js2-vars")

; ---- static helpers: a node's tag (a string), lists as (item rest) cons lists ----

; The tag of AST node x, or nil when x is not a node (a list, a name, nothing).
(define (jt-tag x)
  (if (= (kind x) "table")
      (if (= (kind (get x 1)) "string") (get x 1) nil)
      nil))

(define (jt-member? name xs)
  (cond ((not xs) #f)
        ((= (get xs 1) name) #t)
        (else (jt-member? name (get xs 2)))))

(define (jt-add name xs) (if (jt-member? name xs) xs (list name xs)))

; Whether the parameter list ps (1-indexed patterns) binds the name n, from index i on.
(define (jt-param-has? n ps i)
  (cond ((not ps) #f)
        ((> i (len ps)) #f)
        ((jt-member? n (jt2-pat-names (get ps i) nil)) #t)
        (else (jt-param-has? n ps (+ i 1)))))

; ---- the static pass: the assigned names (a set, for mutability), the var names of a body, the
; uses of this and arguments, closures and continue statements, and strictness. Pure walks: lists,
; never tables.

(define (jt-assigned-walk x acc)
  (if (= (kind x) "table")
      (jt-assigned-kids x 1 (jt-assigned-here x acc))
      acc))

(define (jt-assigned-here x acc)
  (let ((tag (jt-tag x)))
    (cond ((= tag "Assign") (jt-add-target (get x 3) acc))
          ((= tag "Update") (jt-add-target (get x 4) acc))
          ((and (= tag "Call") (= (jt-tag (get x 2)) "Ident") (= (get (get x 2) 2) "eval")) (jt-add JT-EVAL acc))
          ((and (= tag "VarDecl") (= (get x 2) "var")) (jt-decl-names (get x 3) 1 acc))
          ((and (or (= tag "ForIn") (= tag "ForOf")) (not (= (jt-tag (get x 2)) "VarDecl"))) (jt-add-target (get x 2) acc))
          (else acc))))

(define (jt-add-target t acc) (jt2-pat-names t acc))

(define (jt-assigned-kids x i acc)
  (if (> i (len x)) acc (jt-assigned-kids x (+ i 1) (jt-assigned-walk (get x i) acc))))

; The names a body's var declarations bind (not those of nested functions), added to acc.
(define (jt-vars x acc)
  (if (= (kind x) "table")
      (let ((tag (jt-tag x)))
        (cond ((= tag "FuncExpr") acc)
              ((= tag "FuncDecl") acc)
              ((= tag "Arrow") acc)
              ((= tag "Class") acc)
              ((and (= tag "VarDecl") (= (get x 2) "var")) (jt-decl-names (get x 3) 1 acc))
              (else (jt-vars-kids x 1 acc))))
      acc))

(define (jt-vars-kids x i acc)
  (if (> i (len x)) acc (jt-vars-kids x (+ i 1) (jt-vars (get x i) acc))))

(define (jt-decl-names ds i acc)
  (if (> i (len ds)) acc (jt-decl-names ds (+ i 1) (jt2-pat-names (get (get ds i) 2) acc))))

; Whether `this` (what = "This") or `arguments` (what = "arguments") is used in x: arrows inherit
; them, other functions have their own. A super reference uses `this` (its receiver), too.
(define (jt-uses? x what)
  (if (= (kind x) "table")
      (let ((tag (jt-tag x)))
        (cond ((= tag "FuncExpr") #f)
              ((= tag "FuncDecl") #f)
              ((and (= what "This") (or (= tag "This") (= tag "Super"))) #t)
              ((and (= what "arguments") (= tag "Ident") (= (get x 2) "arguments")) #t)
              ((and (= what "new.target") (= tag "Meta") (= (get x 2) "new.target")) #t)
              (else (jt-uses-kids x 1 what))))
      #f))

(define (jt-uses-kids x i what)
  (if (> i (len x)) #f (or (jt-uses? (get x i) what) (jt-uses-kids x (+ i 1) what))))

; Whether x contains a function (of any kind): a per-iteration binding is observable only then.
(define (jt-closure? x)
  (if (= (kind x) "table")
      (let ((tag (jt-tag x)))
        (cond ((= tag "FuncExpr") #t)
              ((= tag "Class") #t)
              ((= tag "FuncDecl") #t)
              ((= tag "Arrow") #t)
              (else (jt-closure-kids x 1))))
      #f))

(define (jt-closure-kids x i)
  (if (> i (len x)) #f (or (jt-closure? (get x i)) (jt-closure-kids x (+ i 1)))))

; Whether a node with tag `want` occurs in x.
(define (jt-find? x want)
  (if (= (kind x) "table")
      (if (= (jt-tag x) want) #t (jt-find-kids x 1 want))
      #f))

(define (jt-find-kids x i want)
  (if (> i (len x)) #f (or (jt-find? (get x i) want) (jt-find-kids x (+ i 1) want))))

; Whether a body starts with the directive "use strict".
(define (jt-strict? stmts i)
  (if (> i (len stmts))
      #f
      (let ((s (get stmts i)))
        (if (and (= (jt-tag s) "ExprStmt") (= (jt-tag (get s 2)) "Str"))
            (or (= (get (get s 2) 2) "use strict") (jt-strict? stmts (+ i 1)))
            #f))))

; A function's length: its parameters before the first default or rest one.
(define (jt-fn-length ps i)
  (if (> i (len ps))
      (- i 1)
      (let ((p (get ps i)))
        (if (or (= (jt-tag p) "DefaultPat") (= (jt-tag p) "Rest"))
            (- i 1)
            (jt-fn-length ps (+ i 1))))))

; ---- environments: the static chain of entries (name value rest facts) ----

(define (jt-mut? name env) (jt-member? name (ic-facts env)))

; An entry keyed `key` with value v, on env, carrying env's facts.
(define (jt-mark key v env) (list key v env (or (ic-facts env) #f) #t))

; Whether a read of the binding `name` may find it in its TDZ: the nearest of its TDZ marker
; (yes), its initialized marker or the binding itself (no).
(define (jt-tdz? env name)
  (cond ((not env) #f)
        ((= (get env 1) (.. "%tdz:" name)) #t)
        ((= (get env 1) (.. "%init:" name)) #f)
        ((= (get env 1) name) #f)
        (else (jt-tdz? (get env 3) name))))

; Whether `name` is a constant: the nearest of its const marker (yes) or its binding (no).
(define (jt-const? env name)
  (cond ((not env) #f)
        ((= (get env 1) (.. "%const:" name)) #t)
        ((= (get env 1) name) #f)
        (else (jt-const? (get env 3) name))))

; The environment after the lexical declarations of a statement that have been initialized.
(define (jt-stmt-env s env)
  (cond ((and (= (jt-tag s) "VarDecl") (not (= (get s 2) "var"))) (jt-init-marks (jt-decl-names (get s 3) 1 nil) env))
        ((= (jt-tag s) "ClassDecl") (jt-mark (.. "%init:" (get (get s 2) 2)) #t env))
        (else env)))

(define (jt-init-marks ns env)
  (if (not ns)
      env
      (jt-init-marks (get ns 2) (jt-mark (.. "%init:" (get ns 1)) #t env))))

; The continue escapes of the labels lbls (a cons list) bound to c: `continue L` in a loop with
; the label L.
(define (jt-cont-env lbls c env)
  (if (not lbls)
      env
      (jt-cont-env (get lbls 2) c (jt-mark (.. "%cont:" (get lbls 1)) c env))))

; ---- reading and writing names ----

(define (jt-ident name env)
  (let ((o (jt-obj-scope env name)))
    (if o
        (es-obj-get o name)
        (let ((c (ic-lookup env name)))
          (if c
              (jt-cell-read c name env)
              (if (= name "undefined") ES-UNDEF (es-global-get name)))))))

; The object of the nearest object scope of env that has the property name, when that scope comes
; before the binding of name (nil when none does). Only the scopes on the static chain are looked at,
; so a name with no object scope on its way to its binding is read as before.
(define (jt-obj-scope env name)
  (cond ((not env) nil)
        ((= (get env 1) name) nil)
        ((or (= (get env 1) JT-WITH) (= (get env 1) JT-VARS))
         (let ((o (cell-get (get env 2))))
           (if (jt-obj-has? o name) o (jt-obj-scope (get env 3) name))))
        (else (jt-obj-scope (get env 3) name))))

; Whether the object o has the property name, not as one of its unscopables.
(define (jt-obj-has? o name)
  (and (es-in name o)
       (let ((u (es-obj-get o (es-well-known-sym "unscopables"))))
         (not (and (es-object-or-fn? u) (es-to-bool (es-obj-get u name)))))))

(define (jt-cell-read c name env)
  (if (jt-tdz? env name)
      (let ((v (cell-get c)))
        (if (= v JT-TDZ) (es-throw-ref-error (.. "Cannot access '" name "' before initialization")) v))
      (cell-get c)))

(define (jt-this env)
  (let ((tc (ic-lookup env JT-THIS)))
    (if tc (jc-this-check (cell-get tc) env) (es-global))))

; Stores v into the name, returning v: a binding's cell, or the global object's property.
(define (jt-put-name name v env)
  (let ((o (jt-obj-scope env name)))
    (if o
        (do (es-obj-set-with o name v (ic-has? env JT-STRICT)) v)
        (let ((c (ic-lookup env name)))
          (if c
              (jt-put-cell c name v env)
              (if (ic-has? env JT-STRICT)
                  (if (es-global-has name) (es-global-set name v) (es-throw-ref-error (.. name " is not defined")))
                  (es-global-set name v)))))))

(define (jt-put-cell c name v env)
  (cond ((jt-const? env name)
         (do (if (jt-tdz? env name)
                 (if (= (cell-get c) JT-TDZ) (es-throw-ref-error (.. "Cannot access '" name "' before initialization")) nil)
                 nil)
             (es-throw-type-error "Assignment to constant variable.")))
        ((jt-tdz? env name)
         (do (if (= (cell-get c) JT-TDZ) (es-throw-ref-error (.. "Cannot access '" name "' before initialization")) nil)
             (cell-set! c v)
             v))
        (else (do (cell-set! c v) v))))

; A declaration's initialization: its own binding (lexical or hoisted var), or the global object's.
(define (jt-decl-set n v env)
  (let ((c (ic-lookup env n)))
    (if c (cell-set! c v) (jt-put-name n v env))))

; ---- expressions ----

(define (jt-expr e env)
  (let ((tag (jt-tag e)))
    (cond ((= tag "Num") (get e 2))
          ((= tag "Str") (get e 2))
          ((= tag "Bool") (= (get e 2) 1))
          ((= tag "Null") ES-NULL)
          ((= tag "Ident") (jt-ident (get e 2) env))
          ((= tag "This") (jt-this env))
          ((= tag "Template") (jt-tmpl (get e 2) 1 env ""))
          ((= tag "Seq") (jt-seq (get e 2) 1 env ES-UNDEF))
          ((= tag "Unary") (jt-unary (get e 2) (get e 3) env))
          ((and (= tag "Binary") (jc-priv-in? e env)) (jc-priv-in e env))
          ((= tag "Binary") (jt-binary (get e 2) (get e 3) (get e 4) env))
          ((= tag "Logical") (jt-logical (get e 2) (get e 3) (get e 4) env))
          ((= tag "Cond") (if (jt-truthy (get e 2) env) (jt-expr (get e 3) env) (jt-expr (get e 4) env)))
          ((= tag "Assign") (jt-assign (get e 2) (get e 3) (get e 4) env))
          ((= tag "Update") (jt-update (get e 2) (get e 3) (get e 4) env))
          ((= tag "Member") (jt-member e env))
          ((= tag "Call") (jt-call e env))
          ((= tag "New") (jt-new e env))
          ((= tag "FuncExpr") (jt-named-fn-expr e env))
          ((= tag "Arrow") (jt-fn-value e env nil))
          ((= tag "Object") (jt-object (get e 2) env))
          ((= tag "Array") (jt-arr (get e 2) env))
          ((= tag "RegExp") (jt2-regexp e))
          ((= tag "Class") (jc-class e env nil))
          ((= tag "Meta") (jc-meta e env))
          ((= tag "Chain") (jt2-chain e env))
          (else (fail (.. "js2: the expression " tag " is not in stage 1"))))))

; Whether node e yields a boolean: a literal, a negation or a comparison of the operators es-binop
; answers with booleans. Its truth is its value, so the test skips es-to-bool.
(define (jt-bool-node? e)
  (let ((tag (jt-tag e)))
    (cond ((= tag "Bool") #t)
          ((= tag "Unary") (= (get e 2) "!"))
          ((= tag "Binary") (jt-cmp-op? (get e 2)))
          (else #f))))

(define JT-CMP-OPS (record "<" #t "<=" #t ">" #t ">=" #t "===" #t "!==" #t "==" #t "!=" #t))
(define (jt-cmp-op? op) (if (get JT-CMP-OPS op) #t #f))

; The truth value of expression e in env.
(define (jt-truthy e env)
  (if (jt-bool-node? e) (jt-expr e env) (es-to-bool (jt-expr e env))))

(define (jt-int-lit? e) (and e (= (jt-tag e) "Num") (= (kind (get e 2)) "int")))

(define (jt-int-expr? e env)
  (and e
       (let ((tag (jt-tag e)))
         (cond ((= tag "Num") (= (kind (get e 2)) "int"))
               ((= tag "Ident") (ic-has? env (.. "%int:" (get e 2))))
               ((= tag "Update") (and (= (jt-tag (get e 4)) "Ident") (ic-has? env (.. "%int:" (get (get e 4) 2)))))
               ((= tag "Binary")
                (let ((op (get e 2)))
                  (and (or (= op "+") (= op "-") (= op "*"))
                       (jt-int-expr? (get e 3) env)
                       (jt-int-expr? (get e 4) env))))
               (else #f)))))

(define (jt-int-only-writes? name x env)
  (if (not (= (kind x) "table"))
      #t
      (let ((tag (jt-tag x)))
        (cond ((or (= tag "With") (= tag "FuncExpr") (= tag "FuncDecl") (= tag "Arrow"))
               (not (jt-assigned-here name x)))
              ((and (= tag "Assign") (= (jt-tag (get x 3)) "Ident") (= (get (get x 3) 2) name))
               (let ((op (get x 2)))
                 (and (or (= op "=") (= op "+=") (= op "-=") (= op "*="))
                      (jt-int-expr? (get x 4) env))))
              ((= tag "For")
               (let ((init (get x 2)))
                 (let ((env2 (if (and init (= (jt-tag init) "VarDecl") (= (len (get init 3)) 1))
                                 (jt-int-decl-marks (get init 3) (get x 5) env)
                                 env)))
                   (and (jt-int-only-writes? name (get x 3) env2)
                        (jt-int-only-writes? name (get x 4) env2)
                        (jt-int-only-writes? name (get x 5) env2)))))
              (else (jt-int-kids? name x 1 env))))))

(define (jt-int-kids? name x i env)
  (if (> i (len x))
      #t
      (if (jt-int-only-writes? name (get x i) env)
          (jt-int-kids? name x (+ i 1) env)
          #f)))

(define (jt-int-decl-marks ds scope env)
  (if (and (= (len ds) 1) (= (kind (get (get ds 1) 2)) "string") (jt-int-lit? (get (get ds 1) 3)))
      (let ((n (get (get ds 1) 2)))
        (let ((e1 (jt-mark (.. "%int:" n) #t env)))
          (if (jt-int-only-writes? n scope e1) e1 env)))
      env))

(define (jt-int-op op)
  (or (= op "+") (= op "-") (= op "*")))

(define (jt-int-cmp op)
  (or (= op "<") (= op "<=") (= op ">") (= op ">=") (= op "===") (= op "!==")))

(define (jt-int-bin op a b)
  (cond ((= op "+") (int+ a b))
        ((= op "-") (int- a b))
        ((= op "*") (int* a b))
        ((= op "<") (< a b))
        ((= op "<=") (<= a b))
        ((= op ">") (> a b))
        ((= op ">=") (>= a b))
        ((= op "===") (= a b))
        (else (not (= a b)))))

(define (jt-binary op l r env)
  (if (and (or (jt-int-op op) (jt-int-cmp op)) (jt-int-expr? l env) (jt-int-expr? r env))
      (let ((a (jt-expr l env))) (jt-int-bin op a (jt-expr r env)))
      (let ((a (jt-expr l env))) (es-binop op a (jt-expr r env)))))

(define (jt-logical op l r env)
  (let ((lv (jt-expr l env)))
    (cond ((= op "&&") (if (es-to-bool lv) (jt-expr r env) lv))
          ((= op "||") (if (es-to-bool lv) lv (jt-expr r env)))
          (else (if (es-nullish? lv) (jt-expr r env) lv)))))

(define (jt-unary op arg env)
  (cond ((= op "typeof") (jt-typeof arg env))
        ((= op "delete") (jt-delete arg env))
        ((= op "void") (do (jt-expr arg env) ES-UNDEF))
        ((= op "-") (jt-neg (jt-expr arg env)))
        (else (es-unop op (jt-expr arg env)))))

(define (jt-neg v)
  (if (and (es-num? v) (= v 0))
      (if (es-same-value v 0) (* -1.0 0.0) 0.0)
      (es-unop "-" v)))

(define (jt-typeof arg env)
  (if (= (jt-tag arg) "Ident")
      (let ((name (get arg 2)))
        (if (or (jt-obj-scope env name) (ic-lookup env name))
            (es-typeof (jt-ident name env))
            (es-typeof-global name)))
      (es-typeof (jt-expr arg env))))

(define (jt-delete arg env)
  (cond ((= (jt-tag arg) "Member")
         (let ((obj (jt-expr (get arg 2) env)))
           (es-obj-delete obj (jt-prop-key (jt-member-key arg env)))))
        ((= (jt-tag arg) "Ident")
         (if (ic-lookup env (get arg 2)) #f (es-obj-delete (es-global) (get arg 2))))
        (else (do (jt-expr arg env) #t))))

(define (jt-tmpl parts i env acc)
  (if (> i (len parts))
      acc
      (jt-tmpl parts (+ i 1) env (.. acc (es-to-str (jt-expr (get parts i) env))))))

(define (jt-seq exprs i env last)
  (if (> i (len exprs)) last (jt-seq exprs (+ i 1) env (jt-expr (get exprs i) env))))

; A property key as the runtime keys it: a symbol, a string, or the string of a computed value.
(define (jt-prop-key k)
  (cond ((= k nil) nil)
        ((= (kind k) "string") k)
        (else (es-prop-key k))))

; A member's key: its name (not computed, a raw string) or its evaluated expression.
(define (jt-member-key e env)
  (if (= (get e 4) 1) (jt-expr (get e 3) env) (get e 3)))

(define (jt-member e env)
  (if (jc-special-member? e env)
      (jc-member e env)
      (let ((obj (jt-expr (get e 2) env)))
        (do (jt2-opt-short e obj env)
            (es-obj-get obj (jt-member-key e env))))))

(define (jt-update op prefix target env)
  (if (= (jt-tag target) "Ident")
      (let ((name (get target 2)))
        (if (ic-has? env (.. "%int:" name))
            (let ((old (jt-ident name env)))
              (let ((nv (if (= op "++") (int+ old 1) (int- old 1))))
                (do (jt-put-name name nv env)
                    (if (= prefix 1) nv old))))
            (let ((old (es-to-numeric (jt-ident name env))))
              (let ((nv (es-update-val op old)))
                (do (jt-put-name name nv env)
                    (if (= prefix 1) nv old))))))
      (if (= (jt-tag target) "Member")
          (if (jc-special-member? target env)
              (jc-update-special op prefix target env)
              (let ((obj (jt-expr (get target 2) env)))
                (let ((key (jt-prop-key (jt-member-key target env))))
                  (let ((old (es-to-numeric (es-obj-get obj key))))
                    (let ((nv (es-update-val op old)))
                      (do (es-obj-set-with obj key nv (ic-has? env JT-STRICT))
                          (if (= prefix 1) nv old)))))))
          (fail "js2: an update of this target is not in stage 1"))))

; An assignment's value and store, by the target: a name or a member.
(define (jt-assign op target ve env)
  (let ((tag (jt-tag target)))
    (cond ((= tag "Ident") (jt-assign-ident op (get target 2) ve env))
          ((= tag "Member") (jt-assign-member op target ve env))
          ((or (= tag "ArrTarget") (= tag "ObjTarget")) (jt2-assign-pat ve target env))
          (else (fail "js2: an assignment to this target is not in stage 1")))))

(define (jt-keep? op old)
  (cond ((= op "&&=") (not (es-to-bool old)))
        ((= op "||=") (es-to-bool old))
        (else (not (es-nullish? old)))))

(define (jt-assign-ident op name ve env)
  (cond ((= op "=") (jt-put-name name (jt-expr-named ve env name) env))
        ((and (or (= op "+=") (or (= op "-=") (= op "*=")))
              (ic-has? env (.. "%int:" name))
              (jt-int-expr? ve env))
         (let ((old (jt-ident name env)))
           (jt-put-name name
                        (cond ((= op "+=") (int+ old (jt-expr ve env)))
                              ((= op "-=") (int- old (jt-expr ve env)))
                              (else (int* old (jt-expr ve env))))
                        env)))
        ((or (= op "&&=") (or (= op "||=") (= op "??=")))
         (let ((old (jt-ident name env)))
           (if (jt-keep? op old) old (jt-put-name name (jt-expr-named ve env name) env))))
        (else (let ((old (jt-ident name env)))
                (jt-put-name name (es-assign-op op old (jt-expr ve env)) env)))))

(define (jt-assign-member op target ve env)
  (if (jc-special-member? target env)
      (jc-assign-special op target ve env)
      (jt-assign-plain op target ve env)))

(define (jt-assign-plain op target ve env)
  (let ((obj (jt-expr (get target 2) env)))
    (let ((key (jt-prop-key (jt-member-key target env))))
      (cond ((= op "=")
             (let ((v (jt-expr ve env)))
               (do (es-obj-set-with obj key v (ic-has? env JT-STRICT)) v)))
            ((or (= op "&&=") (or (= op "||=") (= op "??=")))
             (let ((old (es-obj-get obj key)))
               (if (jt-keep? op old)
                   old
                   (let ((v (jt-expr ve env)))
                     (do (es-obj-set-with obj key v (ic-has? env JT-STRICT)) v)))))
            (else (let ((old (es-obj-get obj key)))
                    (let ((v (es-assign-op op old (jt-expr ve env))))
                      (do (es-obj-set-with obj key v (ic-has? env JT-STRICT)) v))))))))

(define (jt-expr-named e env name) (jc-named-expr e env name))

(define (jt-anon-fn? e)
  (or (= (jt-tag e) "Arrow") (and (= (jt-tag e) "FuncExpr") (not (get e 2)))))

; The arguments of a call from index i on, pushed in order onto the array arr.
(define (jt-args as i env arr)
  (if (> i (len as))
      arr
      (let ((a (get as i)))
        (if (= (jt-tag a) "Spread")
            (let ((items (es-to-iterable-arr (jt-expr (get a 2) env))))
              (do (es-arr-copy-into arr items 0 (es-arr-len items))
                  (jt-args as (+ i 1) env arr)))
            (do (es-arr-push arr (jt-expr a env))
                (jt-args as (+ i 1) env arr))))))

(define (jt-call e env)
  (let ((callee (get e 2)))
    (cond ((= (jt-tag callee) "Super") (jc-super-call e env))
          ((jc-special-member? callee env) (jc-call-member callee (get e 3) env))
          ((= (jt-tag callee) "Member")
           (let ((obj (jt-expr (get callee 2) env)))
             (do (jt2-opt-short callee obj env)
                 (jt2-call-with (es-obj-get obj (jt-member-key callee env)) obj e env))))
          ((= (jt-tag callee) "Ident")
           (let ((o (jt-obj-scope env (get callee 2))))
             (if o
                 (jt2-call-with (es-obj-get o (get callee 2)) o e env)
                 (let ((f (jt-expr callee env)))
                   (if (and (= (get callee 2) "eval") (= f (rawget ES-R "js2-eval")))
                       (jt2-direct-eval (jt-args (get e 3) 1 env (es-arr-new)) env)
                       (jt2-call-with f ES-UNDEF e env))))))
          (else (jt2-call-with (jt-expr callee env) ES-UNDEF e env)))))

(define (jt-new e env)
  (let ((ctor (jt-expr (get e 2) env)))
    (es-new ctor (jt-args (get e 3) 1 env (es-arr-new)))))

; An object literal: its properties in order.
(define (jt-object props env)
  (let ((o (es-obj-new)))
    (do (jt-obj-props o props 1 env) o)))

(define (jt-obj-props o ps i env)
  (if (> i (len ps))
      nil
      (do (jt2-prop o (get ps i) env)
          (jt-obj-props o ps (+ i 1) env))))

(define (jt-arr elems env)
  (let ((a (es-arr-new)))
    (do (jt-arr-elems a elems 1 env) a)))

(define (jt-arr-elems a es i env)
  (if (> i (len es))
      nil
      (let ((el (get es i)))
        (do (cond ((= (jt-tag el) "Spread")
                   (let ((items (es-to-iterable-arr (jt-expr (get el 2) env))))
                     (es-arr-copy-into a items 0 (es-arr-len items))))
                  ((= (jt-tag el) "Hole") (rawset a "length" (+ (es-arr-len a) 1)))
                  (else (es-arr-push a (jt-expr el env))))
            (jt-arr-elems a es (+ i 1) env)))))

; ---- functions. FuncExpr/FuncDecl: {name, params, body, generator, async}; Arrow: {params, body,
; expression body, async}. An arrow's expression body is the body of one return statement.

(define (jt-name name) (if name name ""))

(define (jt-arrow-body e)
  (if (= (get e 4) 1) (list (list "Return" (get e 3))) (get e 3)))

; The value of a function node e named `name` (a string or nil), in env.
(define (jt-fn-value e env name)
  (if (= (jt-tag e) "Arrow")
      (if (= (get e 5) 1)
          (fail "js2: async arrows are not in stage 1")
          (es-fn-wrap-native (fn (raw args) (jt-invoke (get e 2) (jt-arrow-body e) #t env raw args))
                             (jt-name name) (jt-fn-length (get e 2) 1)))
      (if (or (= (get e 5) 1) (= (get e 6) 1))
          (fail "js2: generators and async functions are not in stage 1")
          (es-fn-wrap (fn (raw args) (jt-invoke (get e 3) (get e 4) #f env raw args))
                      (jt-name name) (jt-fn-length (get e 3) 1)))))

; A named function expression binds its own name in a scope of its own.
(define (jt-named-fn-expr e env)
  (let ((n (get e 2)))
    (if n
        (let ((c (cell ES-UNDEF n #t)))
          (let ((f (jt-fn-value e (ic-extend env n c) n)))
            (do (cell-set! c f) f)))
        (jt-fn-value e env nil))))

; A call of a function: its environment, `this` and arguments, parameters, then the body.



; The parameters from index i on, each a cell of its argument (or its default), in order.

; A body's run in its parameters' environment: the var bindings (undefined), the lexical and
; function declarations of its top level, then its statements. Falling off its end returns undefined.
; The var names not parameters, each a cell of undefined.
; ---- declarations and scopes: a block's lexical names are cells from the start, in TDZ; its
; function declarations are cells holding their closures. A script's top level binds let and const
; the same way, and its functions and vars on the global object (top).

(define (jt-lex-marks n vk env)
  (let ((e1 (jt-mark (.. "%tdz:" n) #t env)))
    (if (= vk "const") (jt-mark (.. "%const:" n) #t e1) e1)))

; The closures of the function declarations of stmts from i on: the global object's (top) or
; their cells'.
(define (jt-scope-fns stmts i env top)
  (if (> i (len stmts))
      nil
      (do (if (= (jt-tag (get stmts i)) "FuncDecl") (jt-fn-init (get stmts i) env top) nil)
          (jt-scope-fns stmts (+ i 1) env top))))

(define (jt-fn-init s env top)
  (let ((n (get s 2)))
    (if top
        (if (= top #t)
            (es-global-set n (jt-fn-value s env n))
            (es-obj-set top n (jt-fn-value s env n)))
        (cell-set! (ic-lookup env n) (jt-fn-value s env n)))))

; A script's var names: undefined on the global object, unless it has them already.
(define (jt-script-vars ns)
  (if (not ns)
      nil
      (do (if (es-global-has (get ns 1)) nil (es-global-set (get ns 1) ES-UNDEF))
          (jt-script-vars (get ns 2)))))

; The declarators of a let, const or var statement, from index i on.
(define (jt-decls ds i env vk)
  (if (> i (len ds))
      nil
      (let ((d (get ds i)))
        (let ((p (get d 2)) (init (get d 3)))
          (do (if (or init (not (= vk "var")))
                  (jt2-bind p (if init (jt-expr-named init env (jt2-name-of p)) ES-UNDEF) env "init")
                  nil)
              (jt-decls ds (+ i 1) env vk))))))

; ---- statements. A statement returns the completion value it leaves: its own value, or `last` for
; a statement with none (a declaration, an empty one).

(define (jt-stmt s env ret brk cont last)
  (let ((tag (jt-tag s)))
    (cond ((= tag "ExprStmt") (jt-expr (get s 2) env))
          ((= tag "VarDecl") (do (jt-decls (get s 3) 1 env (get s 2)) last))
          ((= tag "Block") (jt-block (get s 2) env ret brk cont last))
          ((= tag "If") (jt-if s env ret brk cont last))
          ((= tag "Empty") last)
          ((= tag "FuncDecl") last)
          ((= tag "ClassDecl") (do (jc-decl-stmt s env) last))
          ((= tag "Return") (throw ret (if (get s 2) (jt-expr (get s 2) env) ES-UNDEF)))
          ((= tag "Throw") (fail (es-err-wrap (jt-expr (get s 2) env))))
          ((= tag "Break") (jt-break (get s 2) env brk last))
          ((= tag "Continue") (jt-continue (get s 2) env cont last))
          ((= tag "While") (jt-while s env ret last nil))
          ((= tag "DoWhile") (jt-dowhile s env ret last nil))
          ((= tag "For") (jt-for s env ret last nil))
          ((= tag "Labeled") (jt-labeled (get s 2) (get s 3) env ret brk cont last nil))
          ((= tag "Try") (jt-try s env ret brk cont last))
          ((= tag "Switch") (jt2-switch s env ret brk cont))
          ((= tag "ForIn") (jt2-forin s env ret nil))
          ((= tag "ForOf") (jt2-forof s env ret nil))
          ((= tag "With") (jt2-with s env ret brk cont last))
          (else (fail (.. "js2: the statement " tag " is not in stage 1"))))))

; A statement list from index i: each statement in the environment its predecessors leave. An escape
; statement (return, throw, break, continue) leaves the list, so the statements after it never run;
; a declaration leaves the completion value as it found it, so no value is threaded through it.
(define (jt-stmts b i env ret brk cont last)
  (if (> i (len b))
      last
      (let ((s (get b i)))
        (cond ((jt-escapes? s) (jt-stmt s env ret brk cont last))
              ((jt-silent? s) (jt-stmts b (+ i 1) env ret brk cont last))
              ((jt-no-value? s)
               (do (jt-decl-effect s env)
                   (let ((e1 (jt-stmt-env s env)))
                     (let ((e2 (if (and (= (jt-tag s) "VarDecl") (not (= (get s 2) "var")))
                                   (jt-int-decl-marks (get s 3) b e1)
                                   e1)))
                       (jt-stmts b (+ i 1) e2 ret brk cont last)))))
              (else (let ((v (jt-stmt s env ret brk cont last)))
                      (jt-stmts b (+ i 1) (jt-stmt-env s env) ret brk cont v)))))))

(define (jt-escapes? s)
  (let ((tag (jt-tag s)))
    (or (= tag "Return") (or (= tag "Throw") (or (= tag "Break") (= tag "Continue"))))))

; Whether statement s does nothing at run time (its function declaration is hoisted, its empty).
(define (jt-silent? s)
  (let ((tag (jt-tag s)))
    (or (= tag "FuncDecl") (= tag "Empty"))))

; Whether statement s leaves the completion value it was given: a declaration.
(define (jt-no-value? s)
  (let ((tag (jt-tag s)))
    (or (= tag "VarDecl") (= tag "ClassDecl"))))

; The run-time effect of a declaration statement (its bindings' initialization).
(define (jt-decl-effect s env)
  (if (= (jt-tag s) "VarDecl")
      (jt-decls (get s 3) 1 env (get s 2))
      (jc-decl-stmt s env)))

(define (jt-if s env ret brk cont last)
  (if (jt-truthy (get s 2) env)
      (jt-stmt (get s 3) env ret brk cont last)
      (if (get s 4) (jt-stmt (get s 4) env ret brk cont last) ES-UNDEF)))

(define (jt-break l env brk last)
  (if l
      (let ((k (ic-lookup env (.. "%brk:" l)))) (throw k last))
      (throw brk last)))

(define (jt-continue l env cont last)
  (if l
      (let ((k (ic-lookup env (.. "%cont:" l)))) (throw k last))
      (throw cont last)))

(define (jt-test e env) (if e (jt-truthy e env) #t))

(define (jt-opt-expr e env) (if e (jt-expr e env) nil))

; One run of a loop body: its continue escape is c, its break escape k. The body's completion value
; is the one it leaves, or the one a continue or break carries.
(define (jt-iter body env ret k lbls last)
  (if (jt-find? body "Continue")
      (with-break (fn (c) (jt-stmt body (jt-cont-env lbls c env) ret k c last)))
      (jt-stmt body env ret k nil last)))

(define (jt-while s env ret last lbls)
  (if (or (jt-find? (get s 3) "Break") lbls)
      (let ((lc (cell ES-UNDEF "%wc" #t)))
        (with-break (fn (k)
          (while (jt-test (get s 2) env)
            (js-tick)
            (cell-set! lc (jt-iter (get s 3) env ret k lbls (cell-get lc))))
          (cell-get lc))))
      (do (while (jt-test (get s 2) env)
            (js-tick)
            (jt-iter (get s 3) env ret nil lbls ES-UNDEF))
          ES-UNDEF)))

(define (jt-dowhile s env ret last lbls)
  (let ((lc (cell ES-UNDEF "%dc" #t)) (go (cell #t "%dg" #t)))
    (with-break (fn (k)
      (while (cell-get go)
        (js-tick)
        (cell-set! lc (jt-iter (get s 2) env ret k lbls (cell-get lc)))
        (cell-set! go (jt-test (get s 3) env)))
      (cell-get lc)))))

; for (init; test; update) body. A let or const loop whose body or header has a closure gives
; each iteration its own bindings (jt-for-copy); otherwise one binding serves all (jt-for-plain).
; Each iteration binds the loop's names to fresh cells holding the values the last iteration left
; (the copy-back), and runs its update in the new cells, as CreatePerIterationEnvironment does.
; A labelled statement: `break L` leaves it, `continue L` continues the loop it labels (lbls).
(define (jt-labeled name body env ret brk cont last lbls)
  (with-break (fn (k)
    (jt-labeled-body body (jt-mark (.. "%brk:" name) k env) ret brk cont last (list name lbls)))))

(define (jt-labeled-body body env ret brk cont last lbls)
  (let ((tag (jt-tag body)))
    (cond ((= tag "While") (jt-while body env ret last lbls))
          ((= tag "DoWhile") (jt-dowhile body env ret last lbls))
          ((= tag "For") (jt-for body env ret last lbls))
          ((= tag "ForIn") (jt2-forin body env ret lbls))
          ((= tag "ForOf") (jt2-forof body env ret lbls))
          ((= tag "Labeled") (jt-labeled (get body 2) (get body 3) env ret brk cont last lbls))
          (else (jt-stmt body env ret brk cont last)))))

(define (jt-finally fin env ret brk cont)
  (if fin (jt-block fin env ret brk cont ES-UNDEF) nil))

; try, catch, finally. A try or catch body runs in a pcall thunk, and no escape may cross the thunk's
; function (mix: an escape crosses a function). So the thunk makes its own escapes for the ones its
; body can take (jt-esc-names: "ret", "brk", "cont" unlabelled, "%brk:L" and "%cont:L" labelled).
; The return escape is the thunk's tail (mix compiles it as a return from the thunk, so it returns
; the value raw); the others are break frames, and the frame a body leaves sets the state cell st
; to its name, while a body that completes sets st to "%nat". After pcall the statement reads st:
; "" is the return (its value is the pcall's value), "%nat" completes with it, and a name dispatches
; that break or continue outward. The outer escapes reach the thunk as arguments: a closure that refers
; to an escape makes it a run-time escape, so the dispatch never throws a static escape from a helper
; (mix's crossing check). finally runs before the dispatch, and a pending error is rethrown after it.
(define (jt-try s env ret brk cont last)
  (let ((st (cell "" "%st" #t)))
    (let-values ((ok res) (pcall (fn () (jt-thunk s "try" env st nil last ret brk cont))))
      (if ok
          (jt-leave-fin s "try" env ret brk cont st res)
          (if (get s 4)
              (do (cell-set! st "")
                  (let-values ((cok cres) (pcall (fn () (jt-thunk s "catch" env st (es-normalize-err res) last ret brk cont))))
                    (if cok
                        (jt-leave-fin s "catch" env ret brk cont st cres)
                        (jt-fin-fail s env ret brk cont cres))))
              (jt-fin-fail s env ret brk cont res))))))

; The escape names a statement list may take out of itself (nested functions take their own).
(define (jt-esc-names x acc)
  (if (= (kind x) "table")
      (let ((tag (jt-tag x)))
        (cond ((= tag "FuncExpr") acc)
              ((= tag "FuncDecl") acc)
              ((= tag "Arrow") acc)
              ((= tag "Return") (jt-esc-kids x 1 (jt-add "ret" acc)))
              ((= tag "Break") (jt-esc-kids x 1 (jt-add (jt-esc-name "brk" (get x 2)) acc)))
              ((= tag "Continue") (jt-esc-kids x 1 (jt-add (jt-esc-name "cont" (get x 2)) acc)))
              (else (jt-esc-kids x 1 acc))))
      acc))

; Whether an escape name is a label (ret, brk and cont are the unlabelled escapes).
(define (jt-labelled? n) (not (or (= n "ret") (or (= n "brk") (= n "cont")))))

; The names of the escape list L that a body takes out of itself, through env: its labels that env
; binds (a label the body binds itself, as its own continue, is not bound outside it), and its
; unlabelled escapes unless own (a loop's own break, continue and return, which it takes locally).
(define (jt-esc-bound L env own)
  (cond ((not L) nil)
        ((if (jt-labelled? (get L 1)) (ic-lookup env (get L 1)) (not own)) (list (get L 1) (jt-esc-bound (get L 2) env own)))
        (else (jt-esc-bound (get L 2) env own))))

(define (jt-esc-kids x i acc)
  (if (> i (len x)) acc (jt-esc-kids x (+ i 1) (jt-esc-names (get x i) acc))))

(define (jt-esc-name k l) (if l (.. "%" k ":" l) k))

; The statements of a try ("try") or of its catch ("catch").
(define (jt-try-body s which) (if (= which "try") (get s 2) (get s 4)))

; The thunk: the body's frames. The outer escapes are passed in only so that the closure that calls
; it makes them run-time escapes (mix boxes the escapes a closure refers to); it binds none of them.
(define (jt-thunk s which env st err last ret brk cont)
  (with-return (fn (rl) (jt-tf (jt-esc-bound (jt-esc-names (jt-try-body s which) nil) env #f) env st rl nil nil s which err last))))

; The break frames L (a cons list of names, outermost first), then the body. "ret" is the thunk's
; own return escape, bound by jt-thunk. A frame is a local escape: the body it binds sees it, and the
; frame's return (its escape left it) sets the state when the body has not completed.
(define (jt-tf L env st ret brk cont s which err last)
  (if (not L)
      (let ((c (jt-tbody s which env ret brk cont err last)))
        (do (cell-set! st "%nat") c))
      (let ((name (get L 1)))
        (if (= name "ret")
            (jt-tf (get L 2) env st ret brk cont s which err last)
            (let ((w (with-break (fn (k) (jt-tf-in (get L 2) name k env st ret brk cont s which err last)))))
              (do (if (= (cell-get st) "") (cell-set! st name) nil) w))))))

(define (jt-tf-in L name k env st ret brk cont s which err last)
  (jt-tf L (jt-tf-env name k env) st ret
         (if (= name "brk") k brk) (if (= name "cont") k cont)
         s which err last))

(define (jt-tf-env name k env)
  (cond ((= name "brk") env)
        ((= name "cont") env)
        (else (jt-mark name k env))))

(define (jt-tbody s which env ret brk cont err last)
  (if (= which "try")
      (jt-block (get s 2) env ret brk cont last)
      (jt-catch-body s env ret brk cont last err)))

(define (jt-fin-fail s env ret brk cont err)
  (do (jt-finally (get s 5) env ret brk cont) (fail err)))

(define (jt-leave-fin s which env ret brk cont st r)
  (do (jt-finally (get s 5) env ret brk cont)
      (jt-leave s which env ret brk cont st r)))

(define (jt-leave s which env ret brk cont st r)
  (jt-leave-st (jt-esc-bound (jt-esc-names (jt-try-body s which) nil) env #f) st r env ret brk cont))

; The state st after a body that left by L's escapes (or completed, or returned): its value r.
(define (jt-leave-st L st r env ret brk cont)
  (let ((tag (cell-get st)))
    (cond ((= tag "%nat") r)
          ((= tag "") (jt-esc-throw "ret" r env ret brk cont))
          (else (jt-disp L tag r env ret brk cont)))))

(define (jt-disp L tag w env ret brk cont)
  (cond ((not L) w)
        ((= (get L 1) tag) (jt-esc-throw (get L 1) w env ret brk cont))
        (else (jt-disp (get L 2) tag w env ret brk cont))))

(define (jt-esc-throw name w env ret brk cont)
  (cond ((= name "ret") (throw ret w))
        ((= name "brk") (throw brk w))
        ((= name "cont") (throw cont w))
        (else (let ((k (ic-lookup env name))) (throw k w)))))

(define (jt-catch-body s env ret brk cont last err)
  (let ((p (get s 3)))
    (if p
        (jt2-catch-cells (jt2-pat-names p nil) p env err s ret brk cont last)
        (jt-block (get s 4) env ret brk cont last))))

; A call of a function: its environment (with `this` when the body uses it), its arguments object
; when it uses `arguments`, its parameters, then its body. Each stage calls the next directly.
(define (jt-invoke ps body arrow env raw args)
  (let ((fenv (if (jt-strict? body 1) (jt-mark JT-STRICT #t env) env)))
    (if (and (not arrow) (or (jt-uses? body "new.target") (jt-uses? ps "new.target") (jt-has-eval? body)))
        (let ((nc (cell (es-take-new-target) JT2-NT #f)))
          (jt-invoke-this ps body arrow (jt-mark JT2-NT nc fenv) raw args))
        (jt-invoke-this ps body arrow fenv raw args))))

; A call's `this` (when the body uses it) and its arguments' bindings, in the environment of the call.
(define (jt-invoke-this ps body arrow env raw args)
  (if (and (not arrow) (or (jt-uses? body "This") (jt-uses? ps "This")))
      (let ((tc (cell (if (ic-has? env JT-STRICT) raw (jt-sloppy-this raw)) JT-THIS #f)))
        (jt-args-stage ps body arrow (jt-mark JT-THIS tc env) args))
      (jt-args-stage ps body arrow env args)))

(define (jt-args-stage ps body arrow env args)
  (if (and (not arrow) (or (jt-uses? body "arguments") (jt-uses? ps "arguments")))
      (let ((ac (cell (jt-make-args args) "arguments" (ic-mut? "arguments" env))))
        (jt-params-bind ps 1 args (ic-extend env "arguments" ac) body))
      (jt-params-bind ps 1 args env body)))

(define (jt-sloppy-this v)
  (cond ((es-nullish? v) (es-global))
        ((es-object-or-fn? v) v)
        (else (es-to-object v))))

(define (jt-make-args args)
  (let ((o (es-obj-new)) (n (es-arr-len args)))
    (do (jt-copy-args o args 0 n)
        (es-def-data-desc o "length" n #t #f #t)
        o)))

(define (jt-copy-args o args i n)
  (if (< i n)
      (do (es-def-enum o (es-to-str i) (es-arg args i))
          (jt-copy-args o args (+ i 1) n))
      nil))

; The parameters from index i on, each a cell of its argument (or its default), in order; then the body.
(define (jt-params-bind ps i args env body)
  (if (jt2-simple-params? ps i)
      (jt2-simple-cells ps i env args body)
      (jt2-params-cells (jt2-param-names ps i nil) ps i env args body)))

(define (jt-default v def env)
  (if (= v ES-UNDEF) (jt-expr def env) v))

; A body's run in its parameters' environment: the var bindings (undefined), then its top-level
; lexical and function declarations, then its statements. Falling off its end returns undefined.
(define (jt-body-run ps body env)
  (with-return (fn (ret)
    (if (jt-has-eval? body)
        (let ((c (cell (es-obj-new) JT-VARS #f)))
          (jt-var-cells (jt-vars body nil) ps body (jt-mark JT-VARS c env) ret))
        (jt-var-cells (jt-vars body nil) ps body env ret)))))

(define (jt-var-cells names ps body env ret)
  (if (not names)
      (do (jt-scope-cells body 1 env #f ret nil nil ES-UNDEF) ES-UNDEF)
      (let ((n (get names 1)))
        (if (jt-param-has? n ps 1)
            (jt-var-cells (get names 2) ps body env ret)
            (let ((c (cell ES-UNDEF n #t)))
              (jt-var-cells (get names 2) ps body (ic-extend env n c) ret))))))

; ---- declarations and scopes: a block's lexical names are cells from the start, in TDZ; its
; function declarations are cells holding their closures. A script's top level binds let and const
; the same way, and its functions and vars on the global object (top). The statements run at the end
; of the cell chain, so the environment is never passed to a continuation.

(define (jt-scope-cells stmts i env top ret brk cont last)
  (if (> i (len stmts))
      (jt-scope-run stmts env top ret brk cont last)
      (let ((s (get stmts i)) (d (and (= i 1) (jt-simple-leading stmts env))))
        (let ((tag (jt-tag s)))
          (cond (d
                 (let ((n (jt2-simple-name (get d 2))) (v (get (get d 3) 2)) (vk (get s 2)))
                   (let ((c (cell v n #f)))
                     (let ((env2 (ic-extend env n c)))
                       (jt-scope-cells stmts (+ i 1) (if (= vk "const") (jt-mark (.. "%const:" n) #t env2) env2) top ret brk cont last)))))
                ((and (= tag "VarDecl") (not (= (get s 2) "var")))
                 (jt-lex-cells (jt-decl-names (get s 3) 1 nil) (get s 2) env stmts i top ret brk cont last))
                ((= tag "ClassDecl") (jc-scope-class stmts i env top ret brk cont last))
                ((and (= tag "FuncDecl") (not top))
                 (let ((n (get s 2)))
                   (let ((c (cell ES-UNDEF n #t)))
                     (jt-scope-cells stmts (+ i 1) (ic-extend env n c) top ret brk cont last))))
                (else (jt-scope-cells stmts (+ i 1) env top ret brk cont last)))))))

(define (jt-lex-cells ns vk env stmts i top ret brk cont last)
  (if (not ns)
      (jt-scope-cells stmts (+ i 1) env top ret brk cont last)
      (let ((n (get ns 1)))
        (let ((c (cell JT-TDZ n #t)))
          (jt-lex-cells (get ns 2) vk (jt-lex-marks n vk (ic-extend env n c)) stmts i top ret brk cont last)))))

(define (jt-scope-run stmts env top ret brk cont last)
  (do (jt-scope-fns stmts 1 env top)
      (jt-stmts stmts (if (jt-simple-leading stmts env) 2 1) env ret brk cont last)))

; A first simple numeric lexical binding can live as a value in its immutable cell: no later
; assignment or direct eval can observe the initial TDZ state or mutate the binding.
(define (jt-simple-leading stmts env)
  (and (> (len stmts) 0)
       (let ((s (get stmts 1)))
         (and (= (jt-tag s) "VarDecl")
              (let ((vk (get s 2)) (ds (get s 3)))
                (and (or (= vk "let") (= vk "const")) (= (len ds) 1)
                     (let ((d (get ds 1)) (pat (get (get ds 1) 2)) (init (get (get ds 1) 3)))
                       (let ((name (and (or (= (kind pat) "string") (= (jt-tag pat) "Ident")) (jt2-simple-name pat))))
                         (and name init (= (jt-tag init) "Num")
                              (not (jt-mut? name env)) (not (jt-mut? JT-EVAL env)) d)))))))))

(define (jt-block stmts env ret brk cont last)
  (jt-scope-cells stmts 1 env #f ret brk cont last))

; for (init; test; update) body. A let or const loop whose body or header has a closure gives
; each iteration its own bindings (jt-for-copy); otherwise one binding serves all (jt-for-plain).
(define (jt-for s env ret last lbls)
  (let ((init (get s 2)))
    (cond ((and init (= (jt-tag init) "VarDecl") (not (= (get init 2) "var")))
           (jt-for-cells s (get init 3) (jt-decl-names (get init 3) 1 nil) (get init 2) env ret last lbls))
          ((and init (= (jt-tag init) "VarDecl"))
           (do (jt-decls (get init 3) 1 env "var")
               (jt-for-plain s env ret last lbls)))
          (init (do (jt-expr init env) (jt-for-plain s env ret last lbls)))
          (else (jt-for-plain s env ret last lbls)))))

(define (jt-for-cells s ds ns vk env ret last lbls)
  (if (not ns)
      (do (jt-decls ds 1 env vk)
          (let ((e1 (jt-int-decl-marks ds s (jt-init-marks (jt-decl-names ds 1 nil) env))))
            (jt-for-loop s e1 (if (jt-closure? s) (jt-decl-names ds 1 nil) nil) vk ret last lbls)))
      (let ((n (get ns 1)))
        (let ((c (cell JT-TDZ n #t)))
          (jt-for-cells s ds (get ns 2) vk (jt-lex-marks n vk (ic-extend env n c)) ret last lbls)))))

(define (jt-for-loop s env names vk ret last lbls)
  (if names
      (jt-for-copy s names vk env ret last lbls)
      (jt-for-plain s env ret last lbls)))

(define (jt-for-plain s env ret last lbls)
  (if (or (jt-find? (get s 5) "Break") lbls)
      (let ((lc (cell ES-UNDEF "%fc" #t)))
        (with-break (fn (k)
          (while (jt-test (get s 3) env)
            (js-tick)
            (cell-set! lc (jt-iter (get s 5) env ret k lbls (cell-get lc)))
            (jt-opt-expr (get s 4) env))
          (cell-get lc))))
      (do (while (jt-test (get s 3) env)
            (js-tick)
            (jt-iter (get s 5) env ret nil lbls ES-UNDEF)
            (jt-opt-expr (get s 4) env))
          ES-UNDEF)))

; Each iteration binds the loop's names to fresh cells holding the values the last iteration left
; (the copy), and runs its update in the new cells, as CreatePerIterationEnvironment does: the update
; of an iteration runs after its copy and before its test, and the copy is written back after the body.
(define (jt-for-copy s names vk outer ret last lbls)
  (let ((lc (cell ES-UNDEF "%fc" #t)) (ff (cell #t "%ff" #t)))
    (with-break (fn (k)
      (while #t
        (jt-copy-names names names vk outer outer s k lc ff ret lbls))))))

(define (jt-copy-names names ns vk outer env s k lc ff ret lbls)
  (if (not ns)
      (jt-copy-iter names outer env s k lc ff ret lbls)
      (let ((n (get ns 1)))
        (let ((ci (cell (cell-get (ic-lookup outer n)) n (ic-mut? n outer))))
          (jt-copy-names names (get ns 2) vk outer
                         (if (= vk "const") (jt-mark (.. "%const:" n) #t (ic-extend env n ci)) (ic-extend env n ci))
                         s k lc ff ret lbls)))))


(define (jt-copy-iter names outer ienv s k lc ff ret lbls)
  (do (if (cell-get ff) (cell-set! ff #f) (jt-opt-expr (get s 4) ienv))
      (if (jt-test (get s 3) ienv)
          (do (cell-set! lc (jt-iter (get s 5) ienv ret k lbls (cell-get lc)))
              (jt-copy-back names outer ienv))
          (throw k (cell-get lc)))))

; ---- direct eval: a function whose body has an eval call has a variable object (JT-VARS); the names
; of the static chain that a direct eval sees (jt2-scope-obj) are the properties of an object scope.

(define (jt-has-eval? x)
  (if (= (kind x) "table")
      (let ((tag (jt-tag x)))
        (cond ((or (= tag "FuncExpr") (= tag "FuncDecl") (= tag "Arrow") (= tag "Class")) #f)
              ((and (= tag "Call") (= (jt-tag (get x 2)) "Ident") (= (get (get x 2) 2) "eval")) #t)
              (else (jt-has-eval-kids x 1))))
      #f))

(define (jt-has-eval-kids x i)
  (if (> i (len x)) #f (or (jt-has-eval? (get x i)) (jt-has-eval-kids x (+ i 1)))))

; The variable object of the nearest function whose body has a direct eval, or nil (the global object).
(define (jt-vars-obj env)
  (cond ((not env) nil)
        ((= (get env 1) JT-VARS) (cell-get (get env 2)))
        (else (jt-vars-obj (get env 3)))))

; ---- the entries ----

; A script's run: its var names on the global object, its let and const bindings and functions,
; then its statements. Its completion value is the value of its last statement that has one.
(define (jt-run-program script)
  (let ((stmts (get script 2)))
    (let ((env0 (list JT-FACTS #f #f (jt-assigned-walk stmts nil) #t)))
      (let ((env1 (if (jt-strict? stmts 1) (jt-mark JT-STRICT #t env0) env0)))
        (do (jt-script-vars (jt-vars stmts nil))
            ; the script's own return escape, never thrown: a try's closure refers to ret, and a nil
            ; escape there is not one mix can box (as a function's return escape is never nil)
            (with-return (fn (ret)
              (jt-scope-cells stmts 1 env1 #t ret nil nil ES-UNDEF))))))))

(define (jt-run script) (jt-run-program script))
