; js-interp.qc: Minimal ECMA-262 interpreter (Stage 2) over qc/interp-core.qc and qc/es-rt.qc.
; All AST-walking SDO functions are listed in STRUCTURAL so `mix` unfolds the AST completely
; while leaving `es-*` runtime globals residual.
;
; Entry: (ji-run script-ast) -> completion value (defaults to ES-UNDEF). Mix's entry is
; ji-run-program, which runs against the current realm.

(define STRUCTURAL
  '("ji-run" "ji-run-program" "ji-run-in" ("ji-check-script-lex" 1) ("ji-declare-script-lex" 1) ("ji-hoist" 1) ("ji-hoist-plan" 1) ("ji-hoist-finish" 1) ("ji-hoist-init" 1) ("ji-stmts" 1) "ji-unwrap-label" ("ji-stmts-ready" 1) ("ji-stmts-inner" 1) ("ji-stmt" 1) ("ji-stmt-2" 2)
    "ji-hoist-var" ("ji-hoist-vars" 1) ("ji-local-vars" 1) "js-hoist-stmts" "js-hoist-cases" "js-hoist-stmt" "js-hoist-decl"
    ("ji-var-order" 1) "ji-gvar-apply"
    "ji-hoist-lex" "ji-is-global-scope" ("ji-b33-bind" 1) ("ji-script-targets" 1) ("ji-script-body" 1) ("ji-check-global-decls" 2) ("ji-check-global-vars" 1) ("ji-check-global-fns" 1) "ji-check-global-name" "ji-b33-target" "ji-b33-enter" "ji-b33-stmts" "ji-b33-cases" "ji-b33-stmt"
    "ji-for" "ji-for-decls" "ji-for-loop" ("ji-for-cells" 1) ("ji-for-save" 2) ("ji-for-restore" 1) ("ji-for-each" 1) ("ji-loop-body" 2) "ji-switch" ("ji-init-declaration" 1) ("ji-init-decls" 1) ("ji-switch-body" 2) ("ji-switch-find" 2) ("ji-switch-run" 1)
    ("ji-address-body" 1) ("ji-var-slots" 1) ("ji-lex-levels" 1) ("ji-address-scope" 1) ("ji-address-stmt" 1) ("ji-address-decls" 1)
    ("ji-address-expr" 1) ("ji-address-exprs" 1) ("ji-address-stmts" 1) ("ji-address-cases" 1) ("ji-frame-at" 1)
    ("ji-expr" 1) ("ji-bin-steps" 1) ("ji-chain" 1) ("ji-tail-call?" 1) ("ji-tail-expr" 1) "ji-expressions" "ji-expressions?" "ji-logical" "ji-assign" "ji-update" ("ji-call" 1) "ji-args"
    ("ji-make-func" 1)
    ("js-uses-ident?" 1) ("js-uses-ident-list?" 1)
    ("ji-make-arrow" 1) "ji-class" ("ji-private-layout" 1) ("ji-private-levels" 1) ("ji-address-members" 1) "ji-class-members" "ji-init-inst-privs" "ji-init-inst-fields" "ji-init-static-fields"
    "ji-obj" "ji-obj-props" "ji-arr" "ji-arr-elems" ("ji-seq" 1) "ji-tmpl"
    "ji-try" ("ji-call-params" 2) ("ji-init-params" 1) ("ji-pattern-layout" 1) ("ji-simple-layout" 1) ("ji-pattern" 1) ("ji-obj-pat-walk" 1) ("ji-arr-pat-walk" 1) ("ji-loop-head" 1) ("ji-loop-var-env" 1) ("ji-init-loop-var" 1) ("ji-catch-env" 1)
    "ji-unary"
    "ic-ev" ("ic-body" 1) "ic-mut?"
    "ic-lookup" "ic-has?" "ic-vals" "ic-vals*" "ic-params" "ic-bind" "ic-fn" ("ji-resolve-from" 1) ("ji-evars-object" 1) ("ji-eval-var-ref" 1) "ji-has-local?" "ji-lookup-local" "ji-init-b33-fn"
    ("ji-gen-plan" 1) ("ji-gen-plan-from" 1) ("ji-gen-replay-value" 1) ("ji-gen-replay-values" 1) ("ji-gen-stmt" 1) ("ji-init-block-fns" 1) "ji-gen-loop-stmts" "ji-gen-scan" "ji-gen-scan-stmt" "ji-gen-yield-info" "ji-gen-attach-step" ("ji-gen-attach-eager" 3) ("ji-make-gen-fn" 3) "ji-gen-cursor" "ji-gen-step-replay" "ji-gen-step-del"
    "ji-has-module?" "ji-has-use-strict?" "ji-lex-names-pat" "ji-lex-names-arr" "ji-lex-names-obj" "ji-lex-names-decls" ("ji-lex-names-stmts" 1) "ji-has-using?" ("ji-stmts-transfer?" 1) ("ji-cases-transfer?" 1) ("ji-stmt-transfer?" 1) ("ji-hoist-init-fn" 1) ("ji-param-layout" 1) ("ji-param-exprs?" 1) ("ji-param-exprs-from?" 1) ("ji-body-copies" 1) ("ji-activation-layout" 1)
    ("ji-layout-cell" 1) ("ji-bind-layout" 1) ("ji-layout-index" 1) ("ji-layout-suffix" 1) "ji-enter-lex" "ji-hoist-cases-lex" "ji-assign-name" "ji-assign-cell" "ji-put-ref" "ji-store-binding" "ji-needs-arguments?" ("ji-param-eval-env" 3) "ji-ast-any?" "ji-ast-any-list"))

; Binding-time declarations (checked by mix-bta.qc, never enforced): each walker's parameters in
; order, S = must be static (AST, environment shape, indices, flags, names), D = may be dynamic (a
; run-time value: a result, an escape, a cell, a built object or the arguments of a call).
(define BT-SIGS
  '(
  ("ji-run" S)
  ("ji-run-program" S)
  ("ji-declare-script-lex" S)
  ("ji-run-in" S D)
  ("ji-hoist" S S S D S)
  ("ji-hoist-plan" S S S S)
  ("ji-hoist-finish" S S D S)
  ("ji-hoist-init" S S S S D S S S)
  ("ji-stmts" S S S D D D D S)
  ("ji-stmts-inner" S S S D D D D S S)
  ("ji-stmt" S S D D D D)
  ("ji-stmt-2" S S S D D D)
  ("ji-hoist-var" S S S S)
  ("ji-hoist-vars" S S)
  ("ji-local-vars" S S)
  ("ji-var-order" S S)
  ("js-hoist-stmts" S S S S)
  ("js-hoist-cases" S S S S)
  ("js-hoist-stmt" S S S)
  ("js-hoist-decl" S S S)
  ("ji-hoist-lex" S S S)
  ("ji-is-global-scope" S S)
  ("ji-has-local?" S S)
  ("ji-b33-target" S S)
  ("ji-b33-bind" S S S)
  ("ji-script-targets" S)
  ("ji-script-body" S)
  ("ji-check-global-decls" S S)
  ("ji-check-global-vars" S D D)
  ("ji-check-global-fns" S S D D)
  ("ji-check-global-name" S S D D)
  ("ji-b33-enter" S S S S S)
  ("ji-b33-stmts" S S S S S S S)
  ("ji-b33-cases" S S S S S)
  ("ji-b33-stmt" S S S S S)
  ("ji-for" S S D D)
  ("ji-for-decls" S S D D)
  ("ji-init-declaration" S S S S)
  ("ji-init-decls" S S S S S S)
  ("ji-for-loop" S S D S S D)
  ("ji-for-each" S S D D)
  ("ji-loop-body" S S D S D D D)
  ("ji-switch" S S D D)
  ("ji-switch-run" S S D S D D D D S)
  ("ji-expr" S S)
  ("ji-bin-steps" S D S)
  ("ji-logical" S S S S)
  ("ji-assign" S S S S)
  ("ji-update" S S S S)
  ("ji-call" S S S)
  ("ji-args" S S D S)
  ("ji-make-func" S S S)
  ("ji-make-gen-fn" S S S S S S S)
  ("ji-gen-scan" S S S)
  ("ji-gen-yield-info" S)
  ("ji-gen-replay-node" S S)
  ("ji-gen-replay-value" S)
  ("ji-gen-replay-values" S S S)
  ("ji-gen-replay-declaration" S)
  ("ji-ast-any?" S S)
  ("ji-ast-any-list" S S S)
  ("ji-make-arrow" S S S S S S)
  ("ji-class" S S)
  ("ji-class-members" D D S S S D D D D)
  ("ji-obj" S S)
  ("ji-obj-props" D S S S)
  ("ji-arr" S S)
  ("ji-arr-elems" D S S S)
  ("ji-seq" S S S S)
  ("ji-tmpl" S S S D)
  ("ji-try" S S D D D)
  ("ji-call-params" D S S D D)
  ("ji-init-params" S D S S D)
  ("ji-pattern-layout" S S)
  ("ji-simple-layout" S S S)
  ("ji-exclude-key" S D D)
  ("ji-unary" S S S)
  ("ic-ev" S S)
  ("ic-body" S S)
  ("ic-mut?" S S)
  ("ic-lookup" S S)
  ("ic-has?" S S)
  ("ic-vals" S S S)
  ("ic-vals*" S S S)
  ("ic-params" S S S)
  ("ic-bind" S D S S)
  ("ic-fn" S S S S)
  ("ji-has-module?" S S)
  ("ji-has-use-strict?" S S)
  ("ji-param-layout" S S S S)
  ("ji-param-exprs?" S)
  ("ji-param-exprs-from?" S S)
  ("ji-function-levels" S S S S)
  ("ji-address-body" S S S S)
  ("ji-var-slots" S S S)
  ("ji-body-copies" S S S S)
  ("ji-activation-layout" S S S)
  ("ji-needs-arguments?" S S S)
  ("ji-param-eval-env" S S S D)
  ("ji-lex-names-pat" S S S)
  ("ji-lex-names-arr" S S S S S)
  ("ji-lex-names-obj" S S S S S)
  ("ji-lex-names-decls" S S S S)
  ("ji-lex-names-stmts" S S S S)
  ("ji-layout-cell" S S S)
  ("ji-bind-layout" S S S S)
  ("ji-layout-index" S S S)
  ("ji-layout-suffix" S S)
  ("ji-enter-lex" S S S)
  ("ji-catch-env" S S D)
  ("ji-lex-decl" S)
  ("js-direct-call?" S S S)
  ("js-uses-ident?" S S S)
  ("js-uses-ident-list?" S S S S)
  ("ji-using-decl?" S)
  ("ji-has-using?" S S)
  ("ji-stmts-transfer?" S S S)
  ("ji-hoist-init-fn" S S S S)
  ("ji-pattern" S D S S S S)
  ("ji-pattern-value" D S S S S)
  ("ji-arr-pat-walk" S S S D S S)
  ("ji-obj-pat-walk" S S S D S D S)))

; ---- hooks required by qc/interp-core.qc ----

(define (ic-ev e env) (ji-expr e env))
(define (ic-body body env)
  (with-return (fn (ret) (ji-hoist-finish body env ret "function"))))
(define (ic-mut? name env) #t)
(define JI-HOME "%js-home")
(define JI-BLOCK "%js-blk")
(define JI-THIS "%js-this")
(define JI-GEN "%js-gen")
(define JI-ASYNC-GEN "%js-async-gen")
(define JI-INIT-FIELDS "%js-init-fields")
(define JI-WITH "%js-with")
(define JI-EVARS "%js-evars")
(define JI-STRICT "%js-strict")
(define JI-UNRESOLVED "%js-unresolved")
(define JI-B33 "%js-b33")
(define JI-PARAMS "%js-params")
(define JI-IN-PARAM "%js-in-param")
(define JI-PRIV-MAP "%js-priv-map")
(define JI-NEW-TARGET "%js-new-target")
(define JI-LABEL "%js-label:")
(define JI-DISPOSE "%js-dispose")
(define JI-SUPER-DONE "%js-super-done")
(define JI-IN-FIELD "%js-in-field")
(define (ji-set-if! c v) (if c (cell-set! c v)))
(define JI-CHAIN-BRK "%js-chain-brk")
(define JI-TDZ (table))
(define JI-LAST-BOX (table))
(rawset JI-LAST-BOX "has" #f)
(rawset JI-LAST-BOX "v" ES-UNDEF)

(define (ji-last-reset) (rawset JI-LAST-BOX "has" #f))
(define (ji-last-drain last)
  (if (rawget JI-LAST-BOX "has")
      (do (cell-set! last (rawget JI-LAST-BOX "v")) (ji-last-reset))))

(define (ji-has-use-strict? stmts i)
  (if (> i (len stmts))
      #f
      (let ((s (get stmts i)))
        (if (and (= (get s 1) "ExprStmt")
                 (= (get (get s 2) 1) "Str"))
            (if (= (get (get s 2) 2) "use strict")
                #t
                (ji-has-use-strict? stmts (+ i 1)))
            #f))))

; WithBindingObject is always an object. Its visibility can change
; between references, including via a proxy or an unscopables getter.
(define (ji-with-binding? obj name)
  (and (es-in name obj)
       (let ((skip (es-obj-get obj (es-well-known-sym "unscopables"))))
         (not (and (es-object-or-fn? skip) (es-to-bool (es-obj-get skip name)))))))

; Lexical references are binding nodes. Object references carry the
; receiver and strictness of the use site. Global references use nil for
; sloppy code and JI-STRICT for strict code. Operations that only need a
; binding node (typeof, delete, call receiver, declaration) discard that bit.
; Walk object and lexical bindings in their original order. A lexical
; declaration between two with statements hides the outer object even
; when the inner object lacks the property or excludes it.
(define (ji-resolve-binding env name)
  (let ((ref (ji-resolve-ref env name)))
    (if (= ref JI-STRICT) nil ref)))

(define (ji-resolve-ref env name)
  (ji-resolve-from env name #f))

; Resolve the left side before running a getter, initializer or RHS.
; Remember a strict miss, but defer the error to GetValue or PutValue.
; HasBinding must not read a lexical binding still in its TDZ.
(define (ji-resolve-write env name)
  (ji-write-ref (ji-resolve-ref env name) name))

(define (ji-write-ref ref name)
  (if (and (= ref JI-STRICT) (not (or (es-global-has name) (es-in name (es-global)))))
      JI-UNRESOLVED ref))

; Only sloppy code creates with/eval object scopes. A strict closure
; inside one crosses its strict marker before reaching the object.
; Inspect a receiver only at an object scope. The with cell holds the
; original object, while HasBinding must run again on every reference.
(define (ji-resolve-from env name strict)
  (if env
      (let ((key (get env 1)))
        (let ((ref
                (cond ((= key name) env)
                      ((or (= key JI-WITH) (= key JI-EVARS))
                       (let ((binding (get env 2)) (with-object (= key JI-WITH)))
                         (let ((obj (if with-object (cell-get binding) binding)))
                           (if (if with-object (ji-with-binding? obj name) (not (= (rawget obj name) nil)))
                               (list key obj strict) nil))))
                      (else nil))))
          (if ref ref (ji-resolve-from (get env 3) name (or strict (= key JI-STRICT))))))
      (if strict JI-STRICT nil)))

; Eval declarations belong to this activation, regardless of intervening
; object environments. Do not invoke a guest proxy while finding the target.
(define (ji-evars-object env)
  (cond ((not env) nil)
        ((= (get env 1) JI-THIS) nil)
        ((= (get env 1) JI-EVARS) (get env 2))
        (else (ji-evars-object (get env 3)))))

(define (ji-publish-eval-fn env name f)
  (let ((obj (ji-evars-object env)))
    (if obj (rawset obj name f))))

; nil marks an absent key in the syntax. JavaScript keys, including
; null and undefined, use the realm's ToPropertyKey implementation.
(define (ji-prop-key k)
  (if (= k nil) nil (es-prop-key k)))

; Preserve literal names through specialization. Only computed property
; expressions can run guest code. Numeric names still need ToPropertyKey.
(define (ji-property-name raw computed env)
  (cond ((= computed 1) (ji-prop-key (ji-expr raw env)))
        ((= (kind raw) "string") raw)
        (else (ji-prop-key raw))))

; The receiver and optional-chain check precede evaluation of a key.
(define (ji-read-member obj member env)
  (if (= (get member 4) 1)
      (ji-member-get obj (ji-expr (get member 3) env) member env)
      (ji-member-get obj (get member 3) member env)))

; KeyKind in src/js/lower.rs: 0 literal, 1 computed, 2 private.
; A quoted public key can have the same spelling as a private name.
(define (ji-priv-key? key-kind) (= key-kind 2))

(define (ji-priv-bag obj create)
  (if (not (es-tbl? obj))
      nil
      (let ((b (rawget obj "[[PrivateFields]]")))
        (if (and (= b nil) create)
            (let ((nb (table)))
              (rawset obj "[[PrivateFields]]" nb)
              nb)
            b))))

(define (ji-priv-resolve pmap key)
  (if (not (es-tbl? pmap))
      nil
      (let ((tok (rawget pmap key)))
        (if (not (= tok nil))
            tok
            (let ((par (rawget pmap "%parent")))
              (if (es-tbl? par)
                  (ji-priv-resolve par key)
                  nil))))))

; An addressed name selects the current class evaluation's map.
; Names inherited from enclosing classes still follow the parent chain.
(define (ji-private-token member env key)
  (let ((depth (get member "private-depth")))
    (if (= depth nil)
        (let ((pc (ic-lookup env JI-PRIV-MAP)))
          (if pc (ji-priv-resolve (cell-get pc) key)))
        (let ((pc (get (ji-frame-at depth env) 2)))
          (rawget (cell-get pc) key)))))

; Private names are lexical. Allocate an identity for every slot on each
; evaluation of the class, before any computed key or initializer runs.
; Installing the corresponding field on a receiver remains a separate step.
(define (ji-private-layout names i pmap)
  (if (<= i (len names))
      (do (rawset pmap (get names i) (table))
          (ji-private-layout names (+ i 1) pmap))))

(define (ji-priv-def obj tok kind-tag val)
  (if (and (es-object-or-fn? obj) (rawequal (rawget obj ES-EXT-KEY) #f))
      (es-throw-type-error "Cannot add private member to non-extensible object"))
  (let ((bag (ji-priv-bag obj #t)))
    (let ((entry (rawget bag tok)))
      (let ((has (not (= entry nil))))
        (if (or (and has (or (= kind-tag "field") (= kind-tag "method")))
                (and has (= kind-tag "get") (not (= (rawget entry "get") nil)))
                (and has (= kind-tag "set") (not (= (rawget entry "set") nil))))
            (es-throw-type-error "Cannot initialize private member twice on the same object"))
        (let ((e (if has entry (table))))
          (cond ((= kind-tag "get") (rawset e "get" val))
                ((= kind-tag "set") (rawset e "set" val))
                ((= kind-tag "method") (rawset e "v" val) (rawset e "has-v" #t) (rawset e "pm" #t))
                (else (rawset e "v" val) (rawset e "has-v" #t)))
          (rawset bag tok e))))))

(define (ji-priv-lookup obj tok)
  (if (not (es-object-or-fn? obj))
      nil
      (let ((bag (rawget obj "[[PrivateFields]]")))
        (if (= bag nil) nil (rawget bag tok)))))

(define (ji-priv-get obj key tok)
  (let ((e (ji-priv-lookup obj (or tok key))))
    (cond ((not e) (es-throw-type-error (.. "Cannot read private member " key " from an object whose class did not declare it")))
          ((rawget e "has-v") (rawget e "v"))
          ((not (= (rawget e "get") nil)) (es-fn-call (rawget e "get") obj (es-arr-new)))
          (else (es-throw-type-error (.. "Private member " key " was defined without a getter"))))))

(define (ji-priv-set obj key val tok)
  (let ((e (ji-priv-lookup obj (or tok key))))
    (cond ((not e) (es-throw-type-error (.. "Cannot write private member " key " to an object whose class did not declare it")))
          ((rawget e "pm") (es-throw-type-error (.. "Private method " key " is not writable")))
          ((rawget e "has-v") (rawset e "v" val) val)
          ((not (= (rawget e "set") nil))
           (let ((a (es-arr-new))) (es-arr-push a val) (es-fn-call (rawget e "set") obj a) val))
          (else (es-throw-type-error (.. "Private member " key " is not writable"))))))

(define (ji-member-get obj key member env)
  (cond ((ji-priv-key? (get member 4)) (ji-priv-get obj key (ji-private-token member env key)))
        ((and (= key "caller") (es-fn? obj) (rawget obj "[[Legacy]]"))
         (ji-caller obj))
        ((and (= key "arguments") (es-fn? obj) (rawget obj "[[Legacy]]"))
         (let ((a (rawget obj "[[ActiveArguments]]")))
           (if (es-nullish? a) ES-NULL a)))
        (else (es-obj-get obj key))))

; A directive can establish strictness even without a known script
; boundary. Preserve #f for known sloppy code and nil for unknown mode.
(define (ji-known-strict levels)
  (if levels
      (cond ((or (get levels 4) (= (get levels 3) "strict")) #t)
            ((= (get levels 3) "script") #f))))

(define (ji-effective-strict known env)
  (if (= known nil) (ic-has? env JI-STRICT) known))

(define (ji-member-set obj key member val env)
  (if (ji-priv-key? (get member 4))
      (ji-priv-set obj key val (ji-private-token member env key))
      (es-obj-set-with obj key val (ji-effective-strict (get member "strict") env))))

; ---- entry ----

; The syntax walk records (name immutable rest) without allocating guest
; cells. The same list serves as the scope's lexical conflict index.
(define (ji-lex-names-pat pat acc immutable)
  (cond ((not pat) acc)
        ((= (kind pat) "string") (list pat immutable acc))
        ((= (get pat 1) "DefaultPat") (ji-lex-names-pat (get pat 2) acc immutable))
        ((= (get pat 1) "ArrPat") (ji-lex-names-arr (get pat 2) 1 (get pat 3) acc immutable))
        ((= (get pat 1) "ObjPat") (ji-lex-names-obj (get pat 2) 1 (get pat 3) acc immutable))
        (else acc)))

(define (ji-lex-names-arr elems i rest acc immutable)
  (if (> i (len elems))
      (if rest (ji-lex-names-pat rest acc immutable) acc)
      (ji-lex-names-arr elems (+ i 1) rest (ji-lex-names-pat (get elems i) acc immutable) immutable)))

(define (ji-lex-names-obj props i rest acc immutable)
  (if (> i (len props))
      (if rest (ji-lex-names-pat rest acc immutable) acc)
      (ji-lex-names-obj props (+ i 1) rest (ji-lex-names-pat (get (get props i) 3) acc immutable) immutable)))

(define (ji-lex-names-decls decls j acc immutable)
  (if (> j (len decls))
      acc
      (ji-lex-names-decls decls (+ j 1) (ji-lex-names-pat (get (get decls j) 2) acc immutable) immutable)))

; Include declarations inside export wrappers, including default classes.
(define (ji-lex-decl s)
  (let ((tag (get s 1)))
    (cond ((and (= tag "ExportNamed") (get s 2)) (get s 2))
          ((and (= tag "ExportDefault") (= (get (get s 2) 1) "ClassDecl")) (get s 2))
          (else s))))

(define (ji-lex-names-stmts stmts i acc block)
  (if (or (not stmts) (> i (len stmts))) acc
      (let ((d (ji-lex-decl (get stmts i))))
        (let ((tag (get d 1)))
          (ji-lex-names-stmts stmts (+ i 1)
            (cond ((and (= tag "VarDecl") (not (= (get d 2) "var")))
                   (ji-lex-names-decls (get d 3) 1 acc (not (= (get d 2) "let"))))
                  ((and (= tag "ClassDecl") (get (get d 2) 2))
                   (list (get (get d 2) 2) #f acc))
                  ((and block (ji-labeled-function? d))
                   (let ((decl (ji-unwrap-label d))) (list (get decl 2) #f acc decl)))
                  (else acc)) block)))))

; A missing search key asks for the width of the whole layout.
(define (ji-layout-index layout name depth)
  (cond ((not layout) (if (not name) depth))
        ((= (get layout 1) name) depth)
        (else (ji-layout-index (get layout 3) name (+ depth 1)))))

(define (ji-layout-suffix count layout)
  (if (= count 0) layout (ji-layout-suffix (- count 1) (get layout 3))))

; References are (name cell outer [mode ...]). The lexical mode records
; both the write rule and whether a var declaration in eval conflicts.
; Parameters and simple catch names are mutable without that restriction.
; Split the static layout to keep residual let nesting logarithmic.
; Bind the outer half first to preserve allocation and shadowing order.
(define (ji-bind-layout layout outer mode count)
  (let ((width (or count (ji-layout-index layout nil 0))))
    (cond ((= width 0) outer)
          ((= width 1)
           (let ((name (get layout 1))
                 (c (cell (if (= mode "var") ES-UNDEF JI-TDZ) name #t)))
             (if (= mode #t) (list name c outer (if (get layout 2) "const" "let")) (list name c outer))))
          (else
           (let ((half (// width 2))
                 (base (ji-bind-layout (ji-layout-suffix half layout) outer mode (- width half))))
             (ji-bind-layout layout base mode half))))))

; A block function is a lexical declaration even when Annex B also
; publishes it in an outer scope. Direct eval must see the same names
; as closures. A block without declarations needs no environment.
(define (ji-enter-lex layout env block)
  (if layout
      (ji-bind-layout layout (if block (list JI-BLOCK nil env) env) #t nil)
      env))

(define (ji-hoist-lex stmts i env)
  (ji-enter-lex (ji-lex-names-stmts stmts i nil #f) env #f))

; A function's caller belongs to its innermost active invocation.
; Save the shadowed link in the host activation so recursion, re-entry
; and exceptions restore the previous caller without walking a stack.
(define (ji-caller target)
  (let ((links (rawget ES-R "call-stack")))
    (let ((caller (if links (rawget links target) nil)))
      (cond ((not caller) ES-NULL)
            ((rawget caller "[[Strict]]") ES-NULL)
            (else caller)))))

(define (ji-with-frame f body)
  (let ((links (es-call-links)))
    (let ((parent (rawget links "active")) (saved (rawget links f)))
      (rawset links f parent)
      (rawset links "active" f)
      (let-values ((ok res) (pcall body))
        (rawset links "active" parent)
        (rawset links f saved)
        (if ok res (fail res))))))

; Indirect eval enters the defining realm without the caller's bindings.
(define (ji-global-eval global args)
  (let ((tc (cell global JI-THIS #t)))
    (ji-direct-eval args (list JI-THIS tc nil))))

(define (ji-has-module? stmts i)
  (if (or (not stmts) (> i (len stmts))) #f
      (let ((tag (get (get stmts i) 1)))
        (if (or (= tag "Import") (= tag "ExportNamed") (= tag "ExportDefault")
                (= tag "ExportAll") (= tag "ExportFrom"))
            #t
            (ji-has-module? stmts (+ i 1))))))

(define (ji-mod-add-pat pat out)
  (cond ((not pat) out)
        ((= (kind pat) "string") (rawset out pat pat) out)
        ((= (get pat 1) "DefaultPat") (ji-mod-add-pat (get pat 2) out))
        ((= (get pat 1) "ArrPat") (ji-mod-add-arr (get pat 2) 1 (get pat 3) out))
        ((= (get pat 1) "ObjPat") (ji-mod-add-obj (get pat 2) 1 (get pat 3) out))
        (else out)))

(define (ji-mod-add-arr elems i rest out)
  (if (> i (len elems))
      (if rest (ji-mod-add-pat rest out) out)
      (do (js-tick) (ji-mod-add-arr elems (+ i 1) rest (ji-mod-add-pat (get elems i) out)))))

(define (ji-mod-add-obj props i rest out)
  (if (> i (len props))
      (if rest (ji-mod-add-pat rest out) out)
      (do (js-tick) (ji-mod-add-obj props (+ i 1) rest (ji-mod-add-pat (get (get props i) 3) out)))))

(define (ji-mod-add-decls decls i out)
  (if (> i (len decls)) out
      (do (js-tick)
          (ji-mod-add-decls decls (+ i 1) (ji-mod-add-pat (get (get decls i) 2) out)))))

(define (ji-mod-add-specs specs i out)
  (if (> i (len specs)) out
      (do (js-tick)
          (let ((sp (get specs i)))
            (rawset out (get sp 3) (get sp 2))
            (ji-mod-add-specs specs (+ i 1) out)))))

(define (ji-mod-collect-exports stmts i out)
  (if (> i (len stmts)) out
      (let ((s (get stmts i)) (tag (get (get stmts i) 1)))
        (js-tick)
        (cond ((= tag "ExportNamed")
               (let ((d (get s 2)) (src (get s 3)) (specs (get s 4)))
                 (if d
                     (let ((dt (get d 1)))
                       (cond ((= dt "VarDecl") (ji-mod-add-decls (get d 3) 1 out))
                             ((= dt "FuncDecl") (if (get d 2) (rawset out (get d 2) (get d 2))))
                             ((= dt "ClassDecl") (let ((cn (get (get d 2) 2))) (if cn (rawset out cn cn)))))))
                 (if (and (not src) specs) (ji-mod-add-specs specs 1 out))
                 (ji-mod-collect-exports stmts (+ i 1) out)))
              ((= tag "ExportFrom")
               (let ((specs (get s 3)))
                 (if specs (ji-mod-add-specs specs 1 out))
                 (ji-mod-collect-exports stmts (+ i 1) out)))
              ((= tag "ExportDefault")
               (let ((d (get s 2)))
                 (let ((dt (get d 1)))
                   (cond ((and (= dt "FuncDecl") (get d 2)) (rawset out "default" (get d 2)))
                         ((and (= dt "ClassDecl") (get (get d 2) 2)) (rawset out "default" (get (get d 2) 2)))
                         (else (rawset out "default" "%mod-default")))))
               (ji-mod-collect-exports stmts (+ i 1) out))
              (else (ji-mod-collect-exports stmts (+ i 1) out))))))

(define (ji-mod-def-getter ns exp-name loc-name mod-box)
  (let ((gfn (es-fn-wrap-native (fn (th a)
               (let ((ev (rawget mod-box "env"))
                     (rec (rawget mod-box "rec"))
                     (cache (rawget mod-box "cache")))
                 (let ((c (if (and rec cache)
                              (ji-mod-resolve-cell rec exp-name cache (table))
                              (if ev (ic-lookup ev loc-name) nil))))
                   (if c
                       (ji-read-cell c loc-name)
                       (let ((reexp (rawget mod-box "reexp")))
                         (let ((re (if (es-tbl? reexp) (rawget reexp exp-name) nil)))
                           (if (and (not (es-nil? re)) (= (get re 2) "*") rec cache)
                               (rawget (ji-mod-load-rec (get re 1) (rawget rec "path") cache) "ns")
                               (if (es-global-has loc-name)
                                   (es-global-get loc-name)
                                   (es-throw-ref-error (.. loc-name " is not defined"))))))))))
               "" 0)))
    (let ((getters (rawget mod-box "getters")))
      (if (and (es-global-has "Proxy") (es-tbl? getters))
          (do (rawset getters exp-name gfn)
              (es-def-data-desc ns exp-name ES-UNDEF #t #t #f))
          (let ((d (table)))
            (rawset d "get" gfn)
            (rawset d "enumerable" #t)
            (rawset d "configurable" #f)
            (es-define-prop ns exp-name d))))))

(define (ji-mod-populate-ns ns stmts i exp-map seen mod-box)
  (if (> i (len stmts)) ns
      (let ((s (get stmts i)) (tag (get (get stmts i) 1)))
        (js-tick)
        (let ((add (fn (k)
                (if (and (= (kind k) "string") (= (rawget seen k) nil))
                    (let ((loc (rawget exp-map k)))
                      (if (not (= loc nil))
                          (do (rawset seen k #t) (ji-mod-def-getter ns k loc mod-box))))))))
          (cond ((= tag "ExportNamed")
                 (let ((d (get s 2)) (src (get s 3)) (specs (get s 4)))
                   (if d
                       (let ((dt (get d 1)))
                         (cond ((= dt "VarDecl")
                                (let ((loop (fn (self j)
                                        (if (<= j (len (get d 3)))
                                            (let ((p (get (get (get d 3) j) 2)))
                                              (if (= (kind p) "string") (add p))
                                              (self self (+ j 1)))))))
                                  (loop loop 1)))
                               ((= dt "FuncDecl") (add (get d 2)))
                               ((= dt "ClassDecl") (add (get (get d 2) 2))))))
                   (if (and (not src) specs)
                       (let ((loop (fn (self j)
                               (if (<= j (len specs))
                                   (do (add (get (get specs j) 3)) (self self (+ j 1)))))))
                         (loop loop 1)))))
                ((= tag "ExportFrom")
                 (let ((specs (get s 3)))
                   (if specs
                       (let ((loop (fn (self j)
                               (if (<= j (len specs))
                                   (do (add (get (get specs j) 3)) (self self (+ j 1)))))))
                         (loop loop 1)))))
                ((= tag "ExportAll")
                 (let ((exp (get s 3)))
                   (if exp (do (rawset seen exp #t) (ji-mod-def-getter ns exp exp mod-box)))))
                ((= tag "ExportDefault") (add "default")))
          (ji-mod-populate-ns ns stmts (+ i 1) exp-map seen mod-box)))))

(define (ji-mod-collect-imp-ns stmts i imp-ns)
  (if (> i (len stmts)) imp-ns
      (let ((s (get stmts i)) (tag (get (get stmts i) 1)))
        (js-tick)
        (if (= tag "Import")
            (let ((src (get s 2)) (specs (get s 3)))
              (if (and src specs)
                  (let ((loop (fn (self j)
                          (if (<= j (len specs))
                              (let ((sp (get specs j)))
                                (if (and (= (get sp 3) "*") (= (get sp 4) 1)) (rawset imp-ns (get sp 2) src))
                                (self self (+ j 1)))))))
                    (loop loop 1)))))
        (ji-mod-collect-imp-ns stmts (+ i 1) imp-ns))))

(define (ji-mod-collect-reexp stmts i reexp exp-all)
  (ji-mod-collect-reexp-2 stmts i reexp exp-all (ji-mod-collect-imp-ns stmts 1 (table))))

(define (ji-mod-collect-reexp-2 stmts i reexp exp-all imp-ns)
  (if (> i (len stmts)) nil
      (let ((s (get stmts i)) (tag (get (get stmts i) 1)))
        (js-tick)
        (cond ((= tag "ExportFrom")
               (let ((src (get s 2)) (specs (get s 3)))
                 (if (and src specs)
                     (let ((loop (fn (self j)
                             (if (<= j (len specs))
                                 (let ((sp (get specs j)))
                                   (rawset reexp (get sp 3) (list src (get sp 2)))
                                   (self self (+ j 1)))))))
                       (loop loop 1)))))
              ((= tag "ExportNamed")
               (let ((src (get s 3)) (specs (get s 4)))
                 (if (and (not src) specs)
                     (let ((loop (fn (self j)
                             (if (<= j (len specs))
                                 (let ((sp (get specs j)))
                                   (let ((ns-src (rawget imp-ns (get sp 2))))
                                     (if (not (es-nil? ns-src))
                                         (rawset reexp (get sp 3) (list ns-src "*"))))
                                   (self self (+ j 1)))))))
                       (loop loop 1)))))
              ((= tag "ExportAll")
               (let ((src (get s 2)) (exp (get s 3)))
                 (if src
                     (if exp
                         (rawset reexp exp (list src "*"))
                         (es-arr-push exp-all src))))))
        (ji-mod-collect-reexp-2 stmts (+ i 1) reexp exp-all imp-ns))))

(define (ji-mod-resolve-cell dep exp-name cache seen)
  (if (not dep) nil
      (let ((dpath (rawget dep "path")))
        (let ((skey (.. (if dpath dpath "") (.. ":" exp-name))))
          (if (not (es-nil? (rawget seen skey))) nil
              (do (rawset seen skey #t)
                  (let ((box (rawget dep "box")))
                    (let ((reexp (rawget box "reexp"))
                          (exp-map (rawget box "exp-map"))
                          (exp-all (rawget box "exp-all"))
                          (denv (rawget box "env")))
                      (let ((re (if (es-tbl? reexp) (rawget reexp exp-name) nil)))
                        (if (not (es-nil? re))
                            (if (and cache dpath)
                                (let ((t (ji-mod-load-rec (get re 1) dpath cache)))
                                  (if (= (get re 2) "*")
                                      (let ((ns-v (rawget t "ns"))) (if ns-v (cell ns-v exp-name #t) nil))
                                      (ji-mod-resolve-cell t (get re 2) cache seen)))
                                (if denv (ic-lookup denv (get re 2)) nil))
                            (let ((loc (if (es-tbl? exp-map) (rawget exp-map exp-name) nil)))
                              (if (not (es-nil? loc))
                                  (if denv (ic-lookup denv loc) nil)
                                  (if (and (not (= exp-name "default")) (es-tbl? exp-all) cache dpath)
                                      (let ((n (es-arr-len exp-all)))
                                        (let ((loop (fn (self j)
                                                (if (>= j n) nil
                                                    (let ((t (ji-mod-load-rec (es-arg exp-all j) dpath cache)))
                                                      (let ((c (ji-mod-resolve-cell t exp-name cache seen)))
                                                        (if c c (self self (+ j 1)))))))))
                                          (loop loop 0)))
                                      nil)))))))))))))

(define (ji-mod-wrap-ns target mod-box)
  (if (not (es-global-has "Proxy"))
      target
      (let ((h (es-obj-new)) (getters (rawget mod-box "getters")))
        (es-def-method h "set" (fn (ht ha) #f) 4)
        (es-def-method h "get" (fn (ht ha)
          (let ((p (es-arg ha 1)))
            (let ((gf (if (es-tbl? getters) (rawget getters p) nil)))
              (if (not (es-nil? gf)) (es-fn-call gf target (es-arr-new)) (es-obj-get target p))))) 3)
        (es-def-method h "getOwnPropertyDescriptor" (fn (ht ha)
          (let ((p (es-arg ha 1)))
            (if (es-sym? p)
                (let ((d (es-get-own-desc target p)))
                  (if (es-nil? d) ES-UNDEF
                      (let ((out (es-obj-new)))
                        (es-obj-set out "value" (rawget d "value"))
                        (es-obj-set out "writable" (not (= (rawget d "writable") #f)))
                        (es-obj-set out "enumerable" (not (= (rawget d "enumerable") #f)))
                        (es-obj-set out "configurable" (not (= (rawget d "configurable") #f)))
                        out)))
                (let ((td (es-get-own-desc target p)))
                  (if (es-nil? td)
                      ES-UNDEF
                      (let ((gf (if (es-tbl? getters) (rawget getters p) nil)))
                        (let ((v (if (not (es-nil? gf)) (es-fn-call gf target (es-arr-new)) (es-obj-get target p)))
                              (out (es-obj-new)))
                          (es-obj-set out "value" v)
                          (es-obj-set out "writable" #t)
                          (es-obj-set out "enumerable" #t)
                          (es-obj-set out "configurable" #f)
                          out))))))) 2)
        (es-def-method h "defineProperty" (fn (ht ha)
          (let ((p (es-arg ha 1)) (desc (es-arg ha 2)))
            (if (es-sym? p)
                (es-fn-call (es-obj-get (es-global-get "Reflect") "defineProperty") (es-global-get "Reflect") (es-args-3 target p desc))
                (let ((td (es-get-own-desc target p)))
                  (if (es-nil? td)
                      #f
                      (let ((gf (if (es-tbl? getters) (rawget getters p) nil)))
                        (let ((cur-v (if (not (es-nil? gf)) (es-fn-call gf target (es-arr-new)) (es-obj-get target p)))
                              (has-cfg (es-in "configurable" desc))
                              (has-enu (es-in "enumerable" desc))
                              (has-wri (es-in "writable" desc))
                              (has-get (es-in "get" desc))
                              (has-set (es-in "set" desc))
                              (has-val (es-in "value" desc)))
                          (if (or (and has-cfg (es-to-bool (es-obj-get desc "configurable")))
                                  (and has-enu (not (es-to-bool (es-obj-get desc "enumerable"))))
                                  (and has-get (not (es-undef? (es-obj-get desc "get"))))
                                  (and has-set (not (es-undef? (es-obj-get desc "set"))))
                                  has-get has-set
                                  (and has-wri (not (es-to-bool (es-obj-get desc "writable")))))
                              #f
                              (if has-val (es-same-value (es-obj-get desc "value") cur-v) #t))))))))) 3)
        (es-def-method h "ownKeys" (fn (ht ha)
          (let ((sks (es-own-keys target #t #f)) (syms (es-own-keys target #t #t)))
            (es-fn-call (es-obj-get sks "sort") sks (es-arr-new))
            (let ((sn (es-arr-len syms)))
              (let ((loop (fn (self j)
                      (if (< j sn)
                          (let ((k (es-arg syms j)))
                            (if (es-sym? k) (es-arr-push sks k))
                            (self self (+ j 1)))))))
                (loop loop 0)))
            sks)) 1)
        (es-new (es-global-get "Proxy") (es-args-2 target h)))))

(define (ji-mod-make-ns stmts mod-box)
  (let ((ns (es-obj-new-proto ES-NULL))
        (exp-map (table))
        (reexp (table))
        (exp-all (es-arr-new))
        (seen (table)))
    (ji-mod-collect-exports stmts 1 exp-map)
    (ji-mod-collect-reexp stmts 1 reexp exp-all)
    (rawset mod-box "exp-map" exp-map)
    (rawset mod-box "reexp" reexp)
    (rawset mod-box "exp-all" exp-all)
    (rawset mod-box "seen" seen)
    (rawset mod-box "getters" (table))
    (ji-mod-populate-ns ns stmts 1 exp-map seen mod-box)
    (es-def-data-desc ns (es-well-known-sym "toStringTag") "Module" #f #f #f)
    (rawset ns ES-EXT-KEY #f)
    (ji-mod-wrap-ns ns mod-box)))

(define (ji-mod-populate-star ns mod-box path cache defer?)
  (let ((tgt (let ((pt (rawget ns ES-PROXY-TARGET))) (if (es-tbl? pt) pt ns)))
        (exp-all (rawget mod-box "exp-all"))
        (seen (rawget mod-box "seen")))
    (if (and (es-tbl? exp-all) (es-tbl? seen) cache path)
        (let ((n (es-arr-len exp-all)) (star-src (table)) (amb (table)))
          (let ((oloop (fn (self i)
                  (if (< i n)
                      (let ((dep (ji-mod-load-rec-mode (es-arg exp-all i) path cache defer? nil)))
                        (let ((dns (rawget dep "ns")))
                          (if (es-tbl? dns)
                              (let ((dtgt (let ((pt (rawget dns ES-PROXY-TARGET))) (if (es-tbl? pt) pt dns))))
                                (let ((ks (es-own-keys dtgt #t #f)))
                                  (let ((kn (es-arr-len ks)))
                                    (let ((iloop (fn (self2 j)
                                            (if (< j kn)
                                                (let ((k (es-arg ks j)))
                                                  (if (and (= (kind k) "string") (not (= k "default")) (es-nil? (rawget seen k)))
                                                      (let ((prev (rawget star-src k)))
                                                        (cond ((es-nil? prev)
                                                               (rawset star-src k dns))
                                                              ((not (= prev dns))
                                                               (rawset amb k #t)))))
                                                  (self2 self2 (+ j 1)))))))
                                      (iloop iloop 0)))))))
                        (self self (+ i 1)))))))
            (oloop oloop 0))
          (rawset tgt ES-EXT-KEY #t)
          (let ((dloop (fn (self i)
                  (if (< i n)
                      (let ((dep (ji-mod-load-rec-mode (es-arg exp-all i) path cache defer? nil)))
                        (let ((dns (rawget dep "ns")))
                          (if (es-tbl? dns)
                              (let ((dtgt (let ((pt (rawget dns ES-PROXY-TARGET))) (if (es-tbl? pt) pt dns))))
                                (let ((ks (es-own-keys dtgt #t #f)))
                                  (let ((kn (es-arr-len ks)))
                                    (let ((iloop (fn (self2 j)
                                            (if (< j kn)
                                                (let ((k (es-arg ks j)))
                                                  (if (and (= (kind k) "string") (not (= k "default"))
                                                           (es-nil? (rawget seen k)) (es-nil? (rawget amb k)))
                                                      (do (rawset seen k #t)
                                                          (ji-mod-def-getter tgt k k mod-box)))
                                                  (self2 self2 (+ j 1)))))))
                                      (iloop iloop 0)))))))
                        (self self (+ i 1)))))))
            (dloop dloop 0))
          (rawset tgt ES-EXT-KEY #f)))))

; Module linking installs all local cells before resolving imports.
; Evaluation initializes the linked cells, including for cached modules.
(define JI-MOD-BOX "%mod-box")
(define (ji-mod-eval-rec rec)
  (if (es-tbl? rec)
      (let ((prev-err (rawget rec "err")))
        (cond ((not (es-nil? prev-err))
               (fail prev-err))
              ((not (rawget rec "eval"))
               (rawset rec "eval" #t)
               (rawset rec "evaluating" #t)
               (let-values ((ok res) (pcall (fn ()
                 (let ((deps (rawget rec "deps")))
                   (if (es-tbl? deps)
                       (let ((dn (es-arr-len deps)))
                         (let ((dloop (fn (self i)
                                 (if (< i dn)
                                     (do (js-tick)
                                         (let ((dep (es-arg deps i)))
                                           (if (and (es-tbl? dep) (rawget dep "linking"))
                                               nil
                                               (ji-mod-eval-rec dep)))
                                         (self self (+ i 1)))))))
                           (dloop dloop 0)))))
                 (let ((stmts (rawget rec "stmts")) (e2 (rawget rec "env")))
                   (if (and stmts e2)
                       (with-return (fn (ret) (ji-hoist-finish stmts e2 ret "module"))))))))
                 (rawset rec "evaluating" #f)
                 (if (not ok)
                     (do (rawset rec "err" res)
                         (fail res)))))))))

(define (ji-mod-eval-defer rec)
  (if (and (es-tbl? rec) (rawget rec "evaluating"))
      (es-throw-type-error "Cannot access deferred module while it is evaluating")
      (ji-mod-eval-rec rec)))

(define (ji-mod-defer-sym-like? p)
  (or (es-sym? p) (= p "then")))

(define (ji-mod-make-defer-ns rec)
  (let ((cached (rawget rec "defer-ns")))
    (if (es-tbl? cached)
        cached
        (let ((target (es-obj-new-proto ES-NULL)) (h (es-obj-new)) (refl (es-global-get "Reflect"))
              (ens (rawget rec "ns")))
          (if (es-tbl? ens)
              (let ((etgt (let ((pt (rawget ens ES-PROXY-TARGET))) (if (es-tbl? pt) pt ens))))
                (let ((ks (es-own-keys etgt #t #f)))
                  (let ((kn (es-arr-len ks)))
                    (let ((kloop (fn (self i)
                            (if (< i kn)
                                (do (js-tick)
                                    (let ((k (es-arg ks i)))
                                      (if (and (= (kind k) "string") (not (= k "then")))
                                          (es-def-data-desc target k ES-UNDEF #t #t #f)))
                                    (self self (+ i 1)))))))
                      (kloop kloop 0))))))
          (es-def-data-desc target (es-well-known-sym "toStringTag") "Deferred Module" #f #f #f)
          (rawset target ES-EXT-KEY #f)
          (es-def-method h "get" (fn (ht ha)
            (let ((p (es-arg ha 1)))
              (if (ji-mod-defer-sym-like? p)
                  (if (es-sym? p)
                      (let ((d (es-get-own-desc target p))) (if (es-nil? d) ES-UNDEF (rawget d "value")))
                      ES-UNDEF)
                  (do (ji-mod-eval-defer rec)
                      (es-obj-get (rawget rec "ns") p))))) 2)
          (es-def-method h "has" (fn (ht ha)
            (let ((p (es-arg ha 1)))
              (if (ji-mod-defer-sym-like? p)
                  (if (es-sym? p) (not (es-nil? (es-get-own-desc target p))) #f)
                  (do (ji-mod-eval-defer rec)
                      (es-in p (rawget rec "ns")))))) 2)
          (es-def-method h "getOwnPropertyDescriptor" (fn (ht ha)
            (let ((p (es-arg ha 1)))
              (if (ji-mod-defer-sym-like? p)
                  (if (es-sym? p)
                      (let ((d (es-get-own-desc target p)))
                        (if (es-nil? d) ES-UNDEF
                            (let ((out (es-obj-new)))
                              (es-obj-set out "value" (rawget d "value"))
                              (es-obj-set out "writable" (not (= (rawget d "writable") #f)))
                              (es-obj-set out "enumerable" (not (= (rawget d "enumerable") #f)))
                              (es-obj-set out "configurable" (not (= (rawget d "configurable") #f)))
                              out)))
                      ES-UNDEF)
                  (do (ji-mod-eval-defer rec)
                      (es-fn-call (es-obj-get refl "getOwnPropertyDescriptor") refl (es-args-2 (rawget rec "ns") p)))))) 2)
          (es-def-method h "ownKeys" (fn (ht ha)
            (ji-mod-eval-defer rec)
            (es-fn-call (es-obj-get refl "ownKeys") refl (es-args-1 (rawget rec "ns")))) 1)
          (es-def-method h "defineProperty" (fn (ht ha)
            (let ((p (es-arg ha 1)) (desc (es-arg ha 2)))
              (if (ji-mod-defer-sym-like? p)
                  (if (es-sym? p)
                      (es-fn-call (es-obj-get refl "defineProperty") refl (es-args-3 target p desc))
                      #f)
                  (do (ji-mod-eval-defer rec)
                      (es-fn-call (es-obj-get refl "defineProperty") refl (es-args-3 (rawget rec "ns") p desc)))))) 3)
          (es-def-method h "deleteProperty" (fn (ht ha)
            (let ((p (es-arg ha 1)))
              (if (ji-mod-defer-sym-like? p)
                  (if (es-sym? p) (es-nil? (es-get-own-desc target p)) #t)
                  (do (ji-mod-eval-defer rec)
                      (es-obj-delete (rawget rec "ns") p))))) 2)
          (es-def-method h "set" (fn (ht ha) #f) 3)
          (es-def-method h "preventExtensions" (fn (ht ha) #t) 1)
          (es-def-method h "isExtensible" (fn (ht ha) #f) 1)
          (es-def-method h "getPrototypeOf" (fn (ht ha) ES-NULL) 1)
          (es-def-method h "setPrototypeOf" (fn (ht ha) (es-null? (es-arg ha 1))) 2)
          (let ((px (es-new (es-global-get "Proxy") (es-args-2 target h))))
            (rawset rec "defer-ns" px)
            px)))))

(define (ji-mod-load-rec spec base-path cache)
  (ji-mod-load-rec-mode spec base-path cache #f nil))

(define (ji-ast-children-tla? node i)
  (if (> i (len node))
      #f
      (do (js-tick)
          (if (ji-ast-has-tla? (get node i))
              #t
              (ji-ast-children-tla? node (+ i 1))))))

(define (ji-ast-has-tla? node)
  (if (not (= (kind node) "table"))
      #f
      (let ((tag (get node 1)))
        (if (not (= (kind tag) "string"))
            (ji-ast-children-tla? node 1)
            (cond ((= tag "Await") #t)
                  ((or (= tag "FuncDecl") (= tag "FuncExpr") (= tag "Arrow") (= tag "Method")) #f)
                  (else (ji-ast-children-tla? node 2)))))))

(define (ji-mod-eval-async-deps rec seen)
  (if (and (es-tbl? rec) (es-nil? (rawget seen rec)))
      (do (rawset seen rec #t)
          (if (not (rawget rec "eval"))
              (if (rawget rec "has-tla")
                  (ji-mod-eval-rec rec)
                  (let ((deps (rawget rec "all-deps")))
                    (if (es-tbl? deps)
                        (let ((dn (es-arr-len deps)))
                          (let ((dloop (fn (self i)
                                  (if (< i dn)
                                      (do (js-tick)
                                          (ji-mod-eval-async-deps (es-arg deps i) seen)
                                          (self self (+ i 1)))))))
                            (dloop dloop 0))))))))))

(define (ji-mod-load-rec-mode spec base-path cache defer? attr-type)
  (let-values ((ok res) (pcall (fn ()
                          (if (not js-mod-load-ast) (es-throw-syntax-error "Cannot resolve module"))
                          (if attr-type
                              (let-values ((abs ast) (js-mod-load-ast spec base-path attr-type)) (list abs ast))
                              (let-values ((abs ast) (js-mod-load-ast spec base-path)) (list abs ast))))))
    (if (not ok)
        (if (es-tbl? res)
            (fail res)
            (let ((msg (if (= (kind res) "string") res "SyntaxError: cannot load module")))
              (if (or (js-str-starts-with msg "TypeError")
                      (js-str-starts-with msg "SyntaxError: cannot resolve bare module specifier"))
                  (es-throw-type-error msg)
                  (es-throw-syntax-error msg))))
        (let ((abs (get res 1)) (ast (get res 2)))
          (let ((ckey (if attr-type (.. abs "::type::" attr-type) abs)))
            (let ((existing (rawget cache ckey)))
              (if (not (= existing nil))
                  (do (if (and (not defer?) (not (rawget existing "linking")))
                          (ji-mod-eval-rec existing))
                      existing)
                  (let ((stmts (get ast 2))
                        (rec (table))
                        (mod-box (table)))
                    (rawset rec "path" abs)
                    (rawset rec "stmts" stmts)
                    (rawset rec "box" mod-box)
                    (rawset rec "eval" #f)
                    (rawset rec "evaluating" #f)
                    (rawset rec "linking" #t)
                    (rawset rec "deps" (es-arr-new))
                    (rawset rec "all-deps" (es-arr-new))
                    (rawset rec "has-tla" (ji-ast-has-tla? stmts))
                    (let ((ns (ji-mod-make-ns stmts mod-box)))
                      (rawset rec "ns" ns)
                      (rawset cache ckey rec)
                      (let ((this-cell (cell ES-UNDEF JI-THIS #t))
                            (dc (cell JI-TDZ "%mod-default" #t))
                            (mbc (cell mod-box JI-MOD-BOX #t)))
                        (let ((env0 (ji-local-vars stmts (ji-hoist-lex stmts 1 (list JI-MOD-BOX mbc (list "%mod-default" dc (list JI-STRICT #t (list JI-THIS this-cell nil))))))))
                          (rawset mod-box "env" env0)
                          (rawset mod-box "rec" rec)
                          (rawset mod-box "cache" cache)
                          (rawset rec "env" env0)
                          (let ((e2 (ji-mod-bind-imports stmts 1 ns env0 abs cache defer?)))
                            (rawset mod-box "env" e2)
                            (rawset rec "env" e2)
                            (ji-mod-populate-star ns mod-box abs cache defer?)
                            (rawset rec "linking" #f)
                            (if (not defer?) (ji-mod-eval-rec rec))
                            rec))))))))))))

(define (ji-mod-bind-imports stmts i ns env base-path cache defer?)
  (if (> i (len stmts)) env
      (let ((s (get stmts i)) (tag (get (get stmts i) 1)))
        (js-tick)
        (cond ((= tag "Import")
               (let ((src (get s 2)) (specs (get s 3)) (is-defer (= (get s 4) 1)) (attr-type (get s 5)) (is-source (= (get s 6) 1)))
                 (if is-source
                     (do (if (and cache base-path)
                             (ji-mod-load-rec-mode src base-path cache #t attr-type))
                         (es-throw-syntax-error "Source phase import is not available"))
                 (let ((dep (if (and cache base-path) (ji-mod-load-rec-mode src base-path cache (or defer? is-defer) attr-type) nil)))
                   (if (and dep cache base-path)
                       (let ((cr (rawget cache base-path)))
                         (if (es-tbl? cr)
                             (do (if (es-tbl? (rawget cr "all-deps")) (es-arr-push (rawget cr "all-deps") dep))
                                 (if (and (not is-defer) (es-tbl? (rawget cr "deps"))) (es-arr-push (rawget cr "deps") dep))))))
                   (if (and dep is-defer (not defer?))
                       (ji-mod-eval-async-deps dep (table)))
                   (let ((dep-ns (if dep (if is-defer (ji-mod-make-defer-ns dep) (rawget dep "ns")) ns))
                         (dep-env (if dep (rawget (rawget dep "box") "env") nil))
                         (dep-exp (if dep (rawget (rawget dep "box") "exp-map") nil)))
                     (let ((loop (fn (self j e)
                             (if (or (not specs) (> j (len specs))) e
                                 (let ((sp (get specs j)))
                                   (let ((loc (get sp 2)) (imp (get sp 3)) (is-ns (and (= (get sp 3) "*") (= (get sp 4) 1))))
                                     (if is-ns
                                         (let ((c (cell dep-ns loc #t)))
                                           (self self (+ j 1) (list loc c e "const")))
                                         (let ((dc (if (and dep cache)
                                                       (ji-mod-resolve-cell dep imp cache (table))
                                                       (let ((lname (if (and dep-exp (not (es-nil? (rawget dep-exp imp)))) (rawget dep-exp imp) imp)))
                                                         (if dep-env (ic-lookup dep-env lname) nil)))))
                                           (if dc
                                               (self self (+ j 1) (list loc dc e "const"))
                                               (if dep
                                                   (let ((v (es-obj-get dep-ns imp)))
                                                     (let ((c (cell v loc #t)))
                                                       (self self (+ j 1) (list loc c e "const"))))
                                                   (self self (+ j 1) e)))))))))))
                       (ji-mod-bind-imports stmts (+ i 1) ns (loop loop 1 env) base-path cache defer?)))))))
              ((or (= tag "ExportFrom") (= tag "ExportAll"))
               (let ((src (get s 2)))
                 (if (and src cache base-path)
                     (let ((dep (ji-mod-load-rec-mode src base-path cache defer? nil))
                           (cr (rawget cache base-path)))
                       (if (and dep (es-tbl? cr) (es-tbl? (rawget cr "deps")))
                           (es-arr-push (rawget cr "deps") dep)))))
               (ji-mod-bind-imports stmts (+ i 1) ns env base-path cache defer?))
              (else (ji-mod-bind-imports stmts (+ i 1) ns env base-path cache defer?))))))

; Module paths are host state. A standalone script needs only the current realm.
(define (ji-run script)
  (ji-run-in script (if js-mod-cur-path (js-mod-cur-path) nil)))

; The specialization entry: a script, never a module, so the module machinery (ji-mod-*) is not in
; the binding-time analysis of its residual, where its writes into tables would make the script's own
; AST and environment dynamic. A script with module syntax is a syntax error here.
(define (ji-check-script-lex ln)
  (if ln
      (do (js-tick)
          (let ((nm (get ln 1)) (g (es-global)))
            (let ((sv (rawget g "[[JiVars]]")) (gl (rawget ES-R "lex")) (d (es-get-own-desc g nm)))
              (if (or (and (es-tbl? sv) (rawget sv nm))
                      (and (es-tbl? gl) (not (= (rawget gl nm) nil)))
                      (and (not (es-nil? d)) (= (rawget d "configurable") #f)))
                  (es-throw-syntax-error (.. "Identifier '" nm "' has already been declared"))
                  (ji-check-script-lex (get ln 3))))))))

; Install names only after the complete declaration check succeeds.
; Block, function and module declarations still allocate local cells.
(define (ji-declare-script-lex layout)
  (if layout
      (do (es-global-lex-declare (get layout 1) (get layout 2))
          (ji-declare-script-lex (get layout 3)))))

(define (ji-run-program script)
  (let ((stmts (get script 2)))
    (if (ji-has-module? stmts 1)
        (es-throw-syntax-error "Cannot use import or export outside a module")
        (ji-script-body stmts))))

; An expression-only script introduces no bindings, disposal scope or
; statement escapes. Its completion is the final expression's value.
(define (ji-expressions? stmts i)
  (and (<= i (len stmts)) (= (get (get stmts i) 1) "ExprStmt")
       (or (= i (len stmts)) (ji-expressions? stmts (+ i 1)))))

(define (ji-expressions stmts i env levels)
  (let ((v (ji-expr (ji-address-expr (get (get stmts i) 2) levels) env)))
    (if (= i (len stmts)) v (ji-expressions stmts (+ i 1) env levels))))

; Only the module context crosses the runtime loader boundary. Lexical
; bindings, including caller-local cells, belong to the referring function.
(define (ji-dynamic-import spec-val mb opts-val defer? source?)
  (let-values ((ok res) (pcall (fn ()
    (let ((spec (es-to-str spec-val)) (abox (table)))
      (if (not (es-undef? opts-val))
          (do (if (not (es-object-or-fn? opts-val))
                  (es-throw-type-error "Import options must be an object"))
              (let ((w (es-obj-get opts-val "with")))
                (if (not (es-undef? w))
                    (do (if (not (es-object-or-fn? w))
                            (es-throw-type-error "Import attributes must be an object"))
                        (let ((ks (es-own-keys w #f #f)))
                          (let ((kn (es-arr-len ks)))
                            (let ((kloop (fn (self i)
                                    (if (< i kn)
                                        (do (js-tick)
                                            (let ((k (es-arg ks i)))
                                              (let ((d (es-get-own-desc w k)))
                                                (if (and (not (es-nil? d)) (not (= (rawget d "enumerable") #f)))
                                                    (let ((av (es-obj-get w k)))
                                                      (if (not (es-str? av))
                                                          (es-throw-type-error "Import attribute value must be a string"))
                                                      (if (= k "type") (rawset abox "type" av))))))
                                            (self self (+ i 1)))))))
                              (kloop kloop 0)))))))))
      (if source?
          (es-throw-syntax-error "Source phase import is not available"))
      (let ((base-path (cond ((and (es-tbl? mb) (es-tbl? (rawget mb "rec")))
                              (rawget (rawget mb "rec") "path"))
                             ((and js-mod-cur-path (not (es-nil? (js-mod-cur-path))))
                              (js-mod-cur-path))
                             (else (rawget ES-R "%mod-base-path"))))
            (cache (if (and (es-tbl? mb) (es-tbl? (rawget mb "cache")))
                       (rawget mb "cache")
                       (rawget ES-R "%mod-cache"))))
        (if (not cache) (es-throw-syntax-error "Dynamic import not supported"))
        (let ((rec (ji-mod-load-rec-mode spec base-path cache defer? (rawget abox "type"))))
          (if defer?
              (do (ji-mod-eval-async-deps rec (table))
                  (ji-mod-make-defer-ns rec))
              (rawget rec "ns"))))))))
    (if (and ES-R (not (es-nil? (rawget ES-R "Promise"))))
        (let ((cap (es-prom-new-cap (rawget ES-R "Promise"))))
          (if ok (es-fa-res cap res) (es-fa-rej cap res))
          (rawget cap "promise"))
        (if ok (es-promise-resolve res) (es-promise-reject (es-normalize-err res))))))

(define (ji-run-in script cur-path)
  (if ES-R
      (do (rawset ES-R "%dyn-import" ji-dynamic-import)
          (rawset ES-R "%mod-cache" (table))
          (if (not (es-nil? cur-path))
              (rawset ES-R "%mod-base-path" cur-path))))
  (let ((stmts (get script 2)))
    (let ((is-mod (or (and js-mod-is-module (js-mod-is-module)) (ji-has-module? stmts 1))))
      (if (not is-mod) (ji-script-body stmts)
          (let ((this-cell (cell ES-UNDEF JI-THIS #t))
                (env0 (list JI-STRICT #t (list JI-THIS this-cell nil)))
                (mod-box (table)) (cache (if ES-R (rawget ES-R "%mod-cache") (table)))
                (ns (ji-mod-make-ns stmts mod-box))
                (dc (cell JI-TDZ "%mod-default" #t))
                (mbc (cell mod-box JI-MOD-BOX #t)))
            (if (not (es-nil? cur-path))
                (let ((rec (table)))
                  (rawset rec "path" cur-path)
                  (rawset rec "stmts" stmts)
                  (rawset rec "box" mod-box)
                  (rawset rec "ns" ns)
                  (rawset rec "eval" #t)
                  (rawset rec "evaluating" #t)
                  (rawset cache cur-path rec)))
            (let ((e0 (ji-local-vars stmts (ji-hoist-lex stmts 1 (list JI-MOD-BOX mbc (list "%mod-default" dc env0))))))
              (rawset mod-box "env" e0)
              (rawset mod-box "cache" cache)
              (if (not (es-nil? cur-path))
                  (let ((cr (rawget cache cur-path)))
                    (if (es-tbl? cr) (do (rawset cr "env" e0) (rawset mod-box "rec" cr)))))
              (let ((e2 (ji-mod-bind-imports stmts 1 ns e0 cur-path cache #f)))
                (rawset mod-box "env" e2)
                (if (not (es-nil? cur-path))
                    (let ((cr (rawget cache cur-path))) (if (es-tbl? cr) (rawset cr "env" e2))))
                (ji-mod-populate-star ns mod-box cur-path cache #f)
                (ji-hoist-finish stmts e2 nil "module"))))))))

; ---- hoisting ----

; Script-scope var/function names are not env entries: they live only on the
; global object. A name the static env does not bind resolves through it.

(define (ji-is-global-scope env is-fn)
  (and (not is-fn) (not (ic-has? env JI-PARAMS)) (not (ic-has? env "%mod-default"))))

(define (ji-set-global name val)
  (if (not (es-global-lex-assign name val))
      (es-obj-set (es-global) name val)))

(define (ji-mark-script-var name)
  (let ((g (es-global)))
    (let ((sv (rawget g "[[JiVars]]")))
      (if (es-tbl? sv) (rawset sv name #t)
          (let ((ns (table))) (rawset ns name #t) (rawset g "[[JiVars]]" ns))))))

; A script's var names are not env entries: the global object gets them in ji-gvar-apply, from the
; static list js-hoist-stmts makes. Hoisting itself only binds the names that are not global.
(define (ji-evars-mode? env)
  (if (not env) #f
      (let ((k (get env 1)))
        (cond ((or (= k JI-THIS) (= k JI-PARAMS)) #f)
              ((= k "%js-evars-mode") #t)
              (else (ji-evars-mode? (get env 3)))))))

; Flatten declaration patterns once in syntax order. The binding pass
; sees names only and reuses existing parameter and var cells.
; Functions share parameter and var cells. In eval a function declaration
; may shadow an outer local. Modules already have their own binding.
(define (ji-hoist-var name env is-fn tag)
  (if (or (ji-is-global-scope env is-fn) (ji-evars-mode? env)
          (and (= tag "Labeled") (ic-has? env JI-STRICT))
          (and (or (not tag) (and (= tag "FuncDecl") (ic-has? env JI-MOD-BOX)))
               (ji-has-local? env name)))
      env
      (let ((c (cell ES-UNDEF name #t))) (list name c env))))

; Allocate in source order. A repeated name reuses the first cell.
(define (ji-hoist-vars names env)
  (if (not names) env
      (ji-hoist-vars (get names 3) (ji-hoist-var (get names 1) env #f (get names 2)))))

; The shared declaration walker traverses statements. Patterns use
; the same name collector as lexical declarations, without guest cells.
(define (js-hoist-decl s names ev)
  (let ((tag (get s 1)))
    (cond ((and (= tag "VarDecl") (= (get s 2) "var"))
           (ji-lex-names-decls (get s 3) 1 names ev))
          ((= tag "With") (js-hoist-stmt (get s 3) names ev))
          (else names))))

(define (ji-b33-target env name)
  (let ((c (ic-lookup env name)))
    (if c c name)))

; Annex B.3.3 candidates in reverse declaration order. The syntax walk
; starts with the formal names in function scope. Only the target cells
; depend on the activation.
(define (ji-b33-stmts stmts i st b-lex sub-lex is-fn in-blk)
  (if (or (not stmts) (> i (len stmts)))
      st
      (let ((s (get stmts i)))
        (ji-b33-stmts stmts (+ i 1)
                      (ji-b33-stmt s st (if (or (= (get s 1) "FuncDecl") (ji-labeled-function? s)) b-lex sub-lex) is-fn in-blk)
                      b-lex sub-lex is-fn in-blk))))

(define (ji-b33-enter stmts st lex is-fn in-blk)
  (ji-b33-stmts stmts 1 st
    (ji-lex-names-stmts stmts 1 lex #f)
    (ji-lex-names-stmts stmts 1 lex in-blk)
    is-fn in-blk))

(define (ji-b33-cases cases i st lex is-fn)
  (if (> i (len cases))
      st
      (ji-b33-cases cases (+ i 1) (let ((stmts (get (get cases i) 3)))
        (ji-b33-stmts stmts 1 st lex (ji-lex-names-stmts stmts 1 lex #t) is-fn #t)) lex is-fn)))

; A candidate is (offset name rest). At script scope the name itself
; is the global target. Keep this static list separate from the writes
; that create global properties. Offsets are sparse, not list indices.
(define (ji-script-targets candidates)
  (if candidates
      (do (ji-gvar-declare (get candidates 2) #f)
          (ji-script-targets (get candidates 3)))))

(define (ji-script-body stmts)
  (let ((strict (ji-has-use-strict? stmts 1))
        (env (if strict (list JI-STRICT #t nil)))
        (levels (list 0 (list) (if strict "strict" "script"))))
    (if (ji-expressions? stmts 1)
        (ji-expressions stmts 1 env levels)
        (let ((layout (ji-lex-names-stmts stmts 1 nil #f))
              (vars (ji-var-order (js-hoist-stmts stmts 1 nil #f) nil))
              (candidates (if strict nil (ji-b33-enter stmts nil nil #f #f))))
          ; Both entry points validate the complete script before publishing
          ; any binding. Reuse the ordered declarations for installation.
          (ji-check-script-lex layout)
          (ji-check-global-decls vars stmts)
          (ji-declare-script-lex layout)
          (ji-gvar-apply vars)
          (ji-script-targets candidates)
          (ji-hoist-init stmts 1 (or (ji-address-stmts stmts 1 levels (list) #t) stmts)
            (if candidates (list JI-B33 candidates env) env) nil "script" nil levels)))))

; Bind local cells in declaration order. Global var creation follows the
; existing reverse order. Offset keys distinguish same-named declarations.
(define (ji-b33-bind candidates env scope)
  (if (not candidates) (list env nil)
      (let ((offset (get candidates 1)) (name (get candidates 2))
            (global (= scope "global-eval")))
        (if global (ji-gvar-declare name #t))
        (let ((st (ji-b33-bind (get candidates 3) env scope)))
          (let ((outer (get st 1)) (targets (get st 2)))
            (cond (global (list outer (list offset name targets)))
                  (else
                   (let ((evb (and (ji-evars-mode? outer) (not (ji-has-local? outer name))
                                   (ji-evars-object outer))))
                     (if evb
                         (do (if (= (rawget evb name) nil) (rawset evb name ES-UNDEF))
                             (list outer (list offset (list "%eval-var" name) targets)))
                         (let ((next (ji-hoist-var name outer (= scope "function") #f)))
                           (list next (list offset (ji-b33-target next name) targets))))))))))))

(define (ji-b33-stmt s st lex is-fn in-blk)
  (if (not s)
      st
      (let ((tag (get s 1)))
        (cond ((and (= tag "FuncDecl") in-blk (not (= (get s 5) 1)) (not (= (get s 6) 1)))
               (let ((name (get s 2)))
                 (if (and name (not (ic-has? lex name)))
                     (list (get s 7) name st)
                     st)))
              ((= tag "Block")
               (ji-b33-enter (get s 2) st lex is-fn #t))
              ((= tag "If")
               (ji-b33-stmt (get s 4) (ji-b33-stmt (get s 3) st lex is-fn #t) lex is-fn #t))
              ((= tag "While") (ji-b33-stmt (get s 3) st lex is-fn in-blk))
              ((= tag "DoWhile") (ji-b33-stmt (get s 2) st lex is-fn in-blk))
              ((= tag "For")
               (let ((init (get s 2)))
                 (ji-b33-stmt (get s 5) st (if (and init (= (get init 1) "VarDecl") (not (= (get init 2) "var"))) (ji-lex-names-decls (get init 3) 1 lex #f) lex) is-fn in-blk)))
              ((or (= tag "ForIn") (= tag "ForOf"))
               (let ((left (get s 2)))
                 (ji-b33-stmt (get s 4) st (if (and left (= (get left 1) "VarDecl") (not (= (get left 2) "var"))) (ji-lex-names-decls (get left 3) 1 lex #f) lex) is-fn in-blk)))
              ((= tag "Switch") ; All clauses share a lexical scope, including unexecuted clauses.
               (let ((cases (get s 3)))
                 (ji-b33-cases cases 1 st (ji-hoist-cases-lex cases 1 lex #f) is-fn)))
              ((or (= tag "Labeled") (= tag "With")) (ji-b33-stmt (get s 3) st lex is-fn in-blk))
              ((= tag "Try")
               (let ((tb (get s 2)) (cp (get s 3)) (cb (get s 4)) (fb (get s 5)))
                 (ji-b33-enter fb (ji-b33-enter cb (ji-b33-enter tb st lex is-fn #t)
                   (if (and cp (not (= (kind cp) "string"))) (ji-lex-names-pat cp lex #f) lex) is-fn #t) lex is-fn #t)))
              (else st)))))

; Global eval publishes the same vars it checked, in declaration order.
; Only a local eval without an eval object still needs a fresh cell plan.
(define (ji-hoist stmts vars env ret scope)
  (let ((bound (if (= scope "global-eval")
                   (do (ji-gvar-apply (ji-var-order vars nil)) env)
                   (ji-hoist-vars (ji-var-order (ji-hoist-plan stmts 1 nil #f) nil) env))))
    (ji-hoist-finish stmts bound ret scope)))

; Modules, static blocks and strict eval have a fresh variable environment with
; no parameters. Use the same ordered, deduplicated slots as a call.
(define (ji-local-vars stmts env)
  (let ((plan (ji-hoist-plan stmts 1 nil #t))
        (slots (ji-var-slots (ji-var-order plan nil) nil nil)))
    (ji-bind-layout slots env "var" nil)))

; Global property creation and conflict checks observe declaration order.
(define (ji-var-order names out)
  (if (not names) out
      (ji-var-order (get names 3) (list (get names 1) (get names 2) out))))

(define (ji-gvar-declare name ev)
  (if (not ev) (ji-mark-script-var name))
  (if (not (es-global-has name))
      (if ev
          (es-global-set name ES-UNDEF)
          (es-def-data-desc (es-global) name ES-UNDEF #t #t #f))))

(define (ji-gvar-apply facts)
  (if facts
      (do (ji-gvar-declare (get facts 1) (get facts 2))
          (ji-gvar-apply (get facts 3)))))

; Keep top-level functions interleaved with var declarations in source
; order. Nested block functions are handled separately by Annex B.
(define (ji-hoist-plan stmts i names is-fn)
  (if (> i (len stmts)) names
      (let ((s (get stmts i)) (tag (get s 1))
            (exported (and (or (= tag "ExportNamed") (= tag "ExportDefault")) (get s 2)))
            (d (or exported s)))
        (ji-hoist-plan stmts (+ i 1)
          (cond ((ji-labeled-function? d)
                 (list (get (ji-unwrap-label d) 2)
                       (if (or is-fn exported) #f tag) names))
                ((= tag "ExportDefault") names)
                (else (js-hoist-stmt d names #f))) is-fn))))

; Only a syntactic candidate needs the enclosing strictness. Keep the
; declaration continuation shared when the runtime scope is unknown.
(define (ji-hoist-finish all-stmts env ret scope)
  (let ((is-fn (or (= scope "function") (= scope "generator")))
        (candidates (if is-fn (get all-stmts "annex-b")
                        (ji-b33-enter all-stmts nil nil #f #f)))
        (prepared
          (if (and candidates (not (ic-has? env JI-STRICT)))
              (let ((st (ji-b33-bind candidates env (if (= scope "generator") "function" scope))))
                (list JI-B33 (get st 2) (get st 1)))
              env)))
    ; Function lexical declarations sit above the variable environment.
    ; Install them before creating any closures, including hoisted functions.
    (let ((layout (if is-fn (ji-lex-names-stmts all-stmts 1 nil #f) nil)))
      (ji-hoist-init all-stmts 1 all-stmts (ji-enter-lex layout prepared #f) ret scope layout (get all-stmts "hoist-levels")))))

; A fixed global property can accept a function only as a value update.
; Its attributes are preserved. Eval creates configurable new properties.
(define (ji-fixed-global? d)
  (and (not (es-nil? d)) (= (rawget d "configurable") #f)))

(define (ji-check-function-desc name d)
  (if (and (ji-fixed-global? d)
           (or (es-desc-is-accessor? d) (= (rawget d "writable") #f) (= (rawget d "enumerable") #f)))
      (es-throw-type-error (.. "Cannot redeclare non-configurable global property '" name "'"))))

(define (ji-publish-global-fn name f ev)
  (let ((gobj (es-global)) (d (es-get-own-desc gobj name)))
    (if (not ev) (ji-mark-script-var name))
    (if (ji-fixed-global? d)
        (let ((nd (table)))
          (ji-check-function-desc name d)
          (rawset nd "value" f)
          (es-define-prop gobj name nd))
        (es-def-data-desc gobj name f #t #t ev))))

(define (ji-hoist-init-fn s env scope outer)
  (let ((name (get s 2))
        (g (or (= scope "script") (= scope "global-eval")))
        (f (ji-make-func s env outer)))
    (if name
        (let ((evb (if (= scope "eval") (ji-evars-object env) nil))
              (depth (if outer (ji-binding-depth outer name)))
              (ref (cond (g nil) (depth (ji-frame-at depth env))
                         (evb (ji-eval-var-ref env name)) (else (ji-resolve-binding env name)))))
          (if ref (ji-store-binding ref f) (if evb (rawset evb name f)))
          (if g (ji-publish-global-fn name f (= scope "global-eval")))))
    f))

(define (ji-hoist-init stmts i all-stmts env ret scope layout outer)
  (if (> i (len stmts))
      (cond ((= scope "generator") (ji-gen-plan-from all-stmts 1 1 env layout (table) 1))
            ((= scope "function")
             (ji-stmts-ready all-stmts 1 env ret nil nil ES-UNDEF scope layout)
             (throw ret ES-UNDEF))
            (else (ji-stmts all-stmts 1 env ret nil nil ES-UNDEF scope)))
      (let ((s (get stmts i)) (tag (get (get stmts i) 1)))
        (cond ((= tag "FuncDecl") (ji-hoist-init-fn s env scope outer))
              ((and (= tag "Labeled") (ji-labeled-function? s) (not (ic-has? env JI-STRICT)))
               (ji-hoist-init-fn (ji-unwrap-label s) env scope outer))
              ((and (= tag "ExportNamed") (get s 2) (= (get (get s 2) 1) "FuncDecl"))
               (ji-hoist-init-fn (get s 2) env scope outer))
              ((and (= tag "ExportDefault") (= (get (get s 2) 1) "FuncDecl"))
               (let ((f (ji-hoist-init-fn (get s 2) env scope outer)))
                 (if (not (get (get s 2) 2)) (es-def-data-desc f "name" "default" #f #f #t))
                 (let ((dc (ic-lookup env "%mod-default"))) (if dc (cell-set! dc f))))))
        (ji-hoist-init stmts (+ i 1) all-stmts env ret scope layout outer))))

; ---- statements ----

(define (ji-using-decl? s)
  (and (= (get s 1) "VarDecl")
       (let ((k (get s 2))) (or (= k "using") (= k "await using")))))

(define (ji-has-using? stmts i)
  (and stmts (<= i (len stmts))
       (or (ji-using-decl? (get stmts i)) (ji-has-using? stmts (+ i 1)))))

(define (ji-sym-prop name)
  (if (es-global-has "Symbol")
      (es-obj-get (es-global-get "Symbol") name)
      ES-UNDEF))

(define (ji-register-dispose env val is-async)
  (if (not (es-nullish? val))
      (if (not (es-object-or-fn? val))
          (es-throw-type-error "Object expected for using declaration")
          (let ((method (if is-async
                            (let ((am (es-obj-get val (ji-sym-prop "asyncDispose"))))
                              (if (es-nullish? am)
                                  (es-obj-get val (ji-sym-prop "dispose"))
                                  am))
                            (es-obj-get val (ji-sym-prop "dispose")))))
            (if (not (es-fn? method))
                (es-throw-type-error "Resource is not disposable")
                (let ((dc (ic-lookup env JI-DISPOSE)))
                  (if dc
                      (let ((rec (table)))
                        (rawset rec "obj" val)
                        (rawset rec "fn" method)
                        (rawset rec "async" is-async)
                        (es-arr-push (cell-get dc) rec)))))))))

(define (ji-is-control-unwind? res)
  (and (es-tbl? res) (not (es-err? res)) (= (rawget res ES-TAG-KEY) nil) (not (= (rawget res "n") nil))))

(define (ji-dispose-scope items has-err err)
  (ji-dispose-all items (- (es-arr-len items) 1) has-err err))

(define (ji-dispose-all items i has-err err)
  (if (< i 0)
      (if has-err (fail err))
      (do (js-tick)
          (let ((rec (es-arg items i)))
            (let-values ((ok derr)
                         (pcall (fn ()
                           (let ((r (es-fn-call (rawget rec "fn") (rawget rec "obj") (es-arr-new))))
                             (if (rawget rec "async") (ji-await-val r))))))
              (if ok
                  (ji-dispose-all items (- i 1) has-err err)
                  (let ((dval (es-normalize-err derr)))
                    (if (and has-err (not (ji-is-control-unwind? err)))
                        (let ((se (if (es-global-has "SuppressedError")
                                      (let ((a (es-arr-new)))
                                        (es-arr-push a dval)
                                        (es-arr-push a (es-normalize-err err))
                                        (es-new (es-global-get "SuppressedError") a))
                                      (let ((o (es-obj-new)))
                                        (rawset o "name" "SuppressedError")
                                        (rawset o "error" dval)
                                        (rawset o "suppressed" (es-normalize-err err))
                                        o))))
                          (ji-dispose-all items (- i 1) #t (es-err-wrap se)))
                        (ji-dispose-all items (- i 1) #t derr)))))))))

; Resolve the syntax before consulting dynamic strictness. A labeled
; loop has no function body for the hoisting pass to specialize.
(define (ji-labeled-function? s)
  (let ((us (ji-unwrap-label s))) (and us (= (get us 1) "FuncDecl") (get us 2))))

(define (ji-unwrap-label s)
  (if (and s (= (get s 1) "Labeled"))
      (ji-unwrap-label (get s 3))
      s))

(define (ji-stmts stmts i env ret brk cont last scope)
  (if (and (= i 1) (not scope))
      (let ((layout (ji-lex-names-stmts stmts 1 nil #t)))
        (let ((inner (ji-enter-lex layout env #t)))
          (ji-init-block-fns layout 0 inner)
          (ji-stmts-ready stmts i inner ret brk cont last scope layout)))
      (ji-stmts-ready stmts i env ret brk cont last scope nil)))

; The layout and frame have the same order, newest declaration first.
; Initialize in source order. Every closure captures the full frame,
; including declarations later in the block or another switch clause.
(define (ji-init-block-fns layout depth env)
  (if layout
      (do (ji-init-block-fns (get layout 3) (+ depth 1) env)
          (let ((decl (get layout 4)))
            (if decl
                (ji-store-binding (ji-frame-at depth env) (ji-make-func decl env nil)))))))

(define (ji-stmts-ready stmts i env ret brk cont last scope layout)
  (if (and (= i 1) (ji-has-using? stmts 1))
      (let ((items (es-arr-new)))
        (let ((dc (cell items JI-DISPOSE #t)))
          ; The disposal record shifts every lexical address by one slot.
          (let ((denv (list JI-DISPOSE dc env))
                (mode (if layout (list JI-DISPOSE #f layout) scope)))
            (let-values ((ok res) (pcall (fn () (ji-stmts-inner stmts 1 denv ret brk cont last scope mode))))
              (ji-dispose-scope items (not ok) res)
              res))))
      (ji-stmts-inner stmts i env ret brk cont last scope (or layout scope))))

; The target selected during hoisting determines publication. An arrow
; inherits arguments, and a script may declare its own arguments binding.
(define (ji-publish-b33 target env name f)
  (cond ((= target name)
         (ji-set-global name f))
        ((and (= (kind target) "table") (= (get target 1) "%eval-var"))
         (ji-publish-eval-fn env name f))
        (else
         (cell-set! target f)
         (ji-publish-eval-fn env name f))))

; A block already instantiated its closure. A bare conditional declaration
; creates a private self binding only if hoisting selected a target.
(define (ji-init-b33-fn s env instantiated)
  (let ((name (get s 2)) (bc (ic-lookup env JI-B33)))
    (let ((tc (ic-lookup bc (get s 7))))
      (if tc
          (let ((f (if instantiated (cell-get (ic-lookup env name))
                       (let ((fc (cell ES-UNDEF name #t)))
                         (let ((closure (ji-make-func s (if name (list name fc env) env) nil)))
                           (cell-set! fc closure)
                           closure)))))
            (ji-publish-b33 tc env name f)
            f)
          ES-UNDEF))))

(define (ji-local-boundary? k)
  (or (= k JI-THIS) (= k JI-PARAMS) (= k JI-BLOCK)))

; Presence is a fact about scope, independent of the cell in a matching entry.
(define (ji-has-local? env name)
  (and env
       (let ((k (get env 1)))
         (or (= k name) (and (not (ji-local-boundary? k)) (ji-has-local? (get env 3) name))))))

(define (ji-lookup-local env name)
  (if (not env)
      nil
      (let ((k (get env 1)))
        (cond ((= k name) (get env 2))
              ((ji-local-boundary? k) nil)
              (else (ji-lookup-local (get env 3) name))))))

(define (ji-stmts-inner stmts i env ret brk cont last scope mode)
  (if (or (not stmts) (> i (len stmts)))
      last
      (let ((s (get stmts i)) (tag (get s 1)) (decl (ji-lex-decl s)))
        (cond ((ji-runtime-declaration? (get decl 1))
               (let ((value (ji-init-declaration decl env scope mode)))
                 (if (= tag "ExportDefault") (ji-set-if! (ic-lookup env "%mod-default") value)))
               (ji-stmts-inner stmts (+ i 1) env ret brk cont last scope mode))
              ((= tag "ExportDefault")
               (let ((d (get s 2)))
                 (if (not (= (get d 1) "FuncDecl"))
                     (let ((rv (ji-stmt d env ret brk cont nil)))
                       (if (= (get d 1) "ExprStmt") (ji-set-fn-name rv (get d 2) "default"))
                       (ji-set-if! (ic-lookup env "%mod-default") rv))))
               (ji-stmts-inner stmts (+ i 1) env ret brk cont last scope mode))
              ((or (= tag "Import") (= tag "ExportNamed") (= tag "ExportAll") (= tag "ExportFrom"))
               (ji-stmts-inner stmts (+ i 1) env ret brk cont last scope mode))
              ((= tag "FuncDecl")
               (if (not scope) (ji-init-b33-fn s env #t))
               (ji-stmts-inner stmts (+ i 1) env ret brk cont last scope mode))
              ((= tag "Empty")
               (ji-stmts-inner stmts (+ i 1) env ret brk cont last scope mode))
              ((= tag "Block")
               (let ((v (ji-stmts (get s 2) 1 env ret brk cont last #f)))
                 (ji-stmts-inner stmts (+ i 1) env ret brk cont v scope mode)))
              ; Only a jump bypasses the normal completion path. Save
              ; this list's value here so a nested initializer cannot
              ; substitute the last statement of a different function.
              ((or (= tag "Break") (= tag "Continue"))
               (rawset JI-LAST-BOX "has" #t)
               (rawset JI-LAST-BOX "v" last)
               (ji-stmt s env ret brk cont nil))
              (else
               (let ((v (ji-stmt s env ret brk cont nil)))
                 (ji-stmts-inner stmts (+ i 1) env ret brk cont v scope mode)))))))

; Function declarations are initialized at scope entry. Variables and
; classes run in source order, including after a generator resumes.
(define (ji-runtime-declaration? tag)
  (or (= tag "VarDecl") (= tag "ClassDecl")))

(define (ji-init-declaration s env scope layout)
  (if (= (get s 1) "VarDecl")
      (ji-init-decls (get s 3) 1 env (get s 2) scope layout)
      (let ((node (get s 2)) (name (get node 2)))
        ; Only a default export can declare an anonymous class.
        (if name
            (let ((cls (ji-class node env)))
              (ji-pattern name cls env layout nil #f)
              cls)
            (ji-class-named node env "default")))))

; Initialize the cells allocated at scope entry. Never extend the environment
; here, since a closure formed before the declaration already holds its cell.
; Only var uses assignment semantics. Resolve its reference before the
; initializer runs. Lexical declarations always initialize a fresh binding,
; even for an omitted initializer, and register resources before binding.
(define (ji-init-decls decls j env vkind scope layout)
  (if (<= j (len decls))
      (let ((d (get decls j)) (pat (get d 2)) (init (get d 3))
            (var (= vkind "var")) (named (= (kind pat) "string")))
        (if (or init (not var))
            (let ((ref (if (and var named (not (= scope "script")))
                            (if (= (get d "depth") nil) (ji-resolve-binding env pat)
                                (ji-frame-at (get d "depth") env))))
                  (val (if init (ji-expr-named init env (if named pat nil)) ES-UNDEF)))
              (if (not var) (ji-register-resource vkind val env))
              (if (and init named) (ji-set-fn-name val init pat))
              (cond ((not var) (ji-pattern pat val env layout nil #f))
                    ((not named) (ji-pattern pat val env "assign" nil #f))
                    ((not (= (get d "depth") nil)) (ji-store-binding ref val))
                    ((and ref (not (= (get ref 1) pat))) (ji-put-ref ref pat val env))
                    (else (if ref (ji-store-binding ref val))
                          (if (or (not ref) (= scope "global-eval")) (es-global-set pat val))))))
        (ji-init-decls decls (+ j 1) env vkind scope layout))))

; A label adds a named break target. It does not replace an enclosing
; loop or switch as the destination of an unlabeled break. Consecutive
; labels share one continue target, passed only to the statement they
; label. The loop refreshes it before executing each iteration's body.
(define (ji-stmt s env ret brk cont cbox)
  (let ((tag (get s 1)))
    (cond ((= tag "Block")
           (ji-stmts (get s 2) 1 env ret brk cont ES-UNDEF #f))
          ((= tag "Empty") ES-UNDEF)
          ((= tag "ExprStmt")
           (ji-expr (get s 2) env))
          ((= tag "If")
           (let ((c (es-to-bool (ji-expr (get s 2) env))))
             (ji-last-reset)
             (let-values ((ok res) (pcall (fn ()
                                            (if c (ji-stmt (get s 3) env ret brk cont nil)
                                                (if (get s 4) (ji-stmt (get s 4) env ret brk cont nil) ES-UNDEF)))))
               (if (and (not ok) (ji-is-control-unwind? res) (not (rawget JI-LAST-BOX "has")))
                   (do (rawset JI-LAST-BOX "has" #t) (rawset JI-LAST-BOX "v" ES-UNDEF)))
               (if ok res (fail res)))))
          ; Normalize loop shape once. Only do-while skips its first test.
          ((= tag "While")
           (ji-for (list tag nil (get s 2) nil (get s 3)) env ret cbox))
          ((= tag "DoWhile")
           (ji-for (list tag nil (get s 3) nil (get s 2)) env ret cbox))
          ((= tag "For")
           (ji-for s env ret cbox))
          ((or (= tag "ForIn") (= tag "ForOf"))
           (ji-for-each s env ret cbox))
          ((= tag "Switch")
           (ji-switch s env ret cont))
          ((= tag "Labeled")
           (let ((v (with-break (fn (k)
             (let ((bc (cell k JI-LABEL #t)) (cc (cell nil JI-LABEL #t)))
               (let ((target (or cbox cc)) (key (.. JI-LABEL (get s 2))))
                 (ji-stmt (get s 3) (list key (list bc target) env) ret brk cont target)))))))
             (if (rawget JI-LAST-BOX "has")
                 (let ((bv (rawget JI-LAST-BOX "v"))) (ji-last-reset) bv)
                 v)))
          (else (ji-stmt-2 tag s env ret brk cont)))))

(define JI-TCO-OK "%js-tco-ok")

; Tail position is a syntax fact. Check strictness and pending cleanup
; only when some result path can actually transfer control to a call.
(define (ji-tail-call? e)
  (let ((tag (get e 1)))
    (cond ((= tag "Call") (not (= (get e 4) 1)))
          ((= tag "Cond") (or (ji-tail-call? (get e 3)) (ji-tail-call? (get e 4))))
          ((= tag "Logical") (ji-tail-call? (get e 4)))
          ((= tag "Seq")
           (let ((xs (get e 2))) (and (> (len xs) 0) (ji-tail-call? (get xs (len xs))))))
          (else #f))))

(define (ji-tail-expr e env)
  (let ((tag (get e 1)))
    (cond ((and (= tag "Call") (not (= (get e 4) 1))) (ji-call e env #t))
          ((= tag "Cond")
           (if (es-to-bool (ji-expr (get e 2) env))
               (ji-tail-expr (get e 3) env)
               (ji-tail-expr (get e 4) env)))
          ((= tag "Logical")
           (let ((op (get e 2)) (lv (ji-expr (get e 3) env)))
             (cond ((= op "&&") (if (es-to-bool lv) (ji-tail-expr (get e 4) env) lv))
                   ((= op "||") (if (es-to-bool lv) lv (ji-tail-expr (get e 4) env)))
                   ((= op "??") (if (es-nullish? lv) (ji-tail-expr (get e 4) env) lv))
                   (else (ji-expr e env)))))
          ((= tag "Seq") (ji-seq (get e 2) 1 env #t))
          (else (ji-expr e env)))))

(define (ji-stmt-2 tag s env ret brk cont)
  (cond ((= tag "Return")
         (let ((re (get s 2)))
           ; Decide eligibility from syntax before consulting live handlers.
           (if (and re (not (= (get s "strict") #f)) (ji-tail-call? re)
                    (ji-effective-strict (get s "strict") env)
                    (= (ic-lookup env JI-TCO-OK) "y") (not (ic-has? env JI-DISPOSE)))
               (throw ret (ji-tail-expr re env))
               (throw ret (if re (ji-expr re env) ES-UNDEF)))))
        ((or (= tag "Break") (= tag "Continue"))
         (let ((lbl (get s 2)) (is-break (= tag "Break")))
           (let ((target (if lbl
                             (let ((pair (ic-lookup env (.. JI-LABEL lbl))))
                               (if pair (cell-get (get pair (if is-break 1 2))) nil))
                             (if is-break brk cont))))
             (if target (throw target nil) ES-UNDEF))))
        ((= tag "Throw") (fail (es-err-wrap (ji-expr (get s 2) env))))
        ((= tag "Try") (ji-try s env ret brk cont))
        ((= tag "With")
         (let ((obj (cell (es-to-object (ji-expr (get s 2) env)) JI-WITH #f)))
           (ji-last-reset)
           (let-values ((ok res) (pcall (fn () (ji-stmt (get s 3) (list JI-WITH obj (list JI-TCO-OK "n" env)) ret brk cont nil))))
             (if (and (not ok) (ji-is-control-unwind? res) (not (rawget JI-LAST-BOX "has")))
                 (do (rawset JI-LAST-BOX "has" #t) (rawset JI-LAST-BOX "v" ES-UNDEF)))
             (if ok res (fail res)))))
        ((= tag "VarDecl")
         (let ((vkind (get s 2)) (scope (if (= vkind "var") env (ji-hoist-lex (list s) 1 env))))
           (ji-init-decls (get s 3) 1 scope vkind #f #f)
           ES-UNDEF))
        ((= tag "ClassDecl") (ji-class (get s 2) env))
        ((= tag "FuncDecl") (ji-init-b33-fn s env #f))
        (else (es-throw-syntax-error (.. "unsupported statement " tag)))))

(define (ji-for s env ret cbox)
  (let ((init (get s 2)))
    (if (and init (ji-using-decl? init))
        (let ((items (es-arr-new)) (dc (cell items JI-DISPOSE #t)))
          (let-values ((ok res) (pcall (fn () (ji-for-decls s (list JI-DISPOSE dc env) ret cbox))))
            (ji-dispose-scope items (not ok) res) res))
        (ji-for-decls s env ret cbox))))

; Private carry cells have no lexical parent. Keep them in layout
; order and transfer values without sharing an iteration's bindings.
(define (ji-for-cells layout)
  (if layout
      (let ((c (cell nil (get layout 1) #t)))
        (list c (ji-for-cells (get layout 3))))))

(define (ji-for-save env carry)
  (if carry
      (let ((binding (get env 2)) (slot (get carry 1)))
        (cell-set! slot (cell-get binding))
        (ji-for-save (get env 3) (get carry 2)))))

(define (ji-for-restore layout carry outer)
  (if (not layout) outer
      (let ((name (get layout 1)) (slot (get carry 1))
            (tail (ji-for-restore (get layout 3) (get carry 2) outer)))
        (let ((fresh (cell (cell-get slot) name #t)))
          (list name fresh tail "let")))))

; Only lexical declarations add bindings. The resolver and execution
; both use the same layout for the initializer, test, body and update.
(define (ji-for-layout init)
  (if (and init (= (get init 1) "VarDecl") (not (= (get init 2) "var")))
      (ji-lex-names-decls (get init 3) 1 nil (not (= (get init 2) "let")))))

; Allocate the entire head before running any initializer. An initializer
; closure retains this environment, separate from the private carry cells.
(define (ji-for-decls s outer ret cbox)
  (let ((init (get s 2))
        (kind (if (and init (= (get init 1) "VarDecl")) (get init 2)))
        (layout (or (get s "layout") (ji-for-layout init)))
        (env (ji-bind-layout layout outer #t nil)))
    (cond (kind (ji-init-decls (get init 3) 1 env kind #f layout))
          (init (ji-expr init env)))
    (let ((fresh (if (= kind "let") layout))
          (carry (ji-for-cells fresh)))
      (ji-for-save env carry)
      (ji-for-loop s (if fresh outer env) ret fresh carry cbox))))

; A let head shares fresh cells across the update, test and body of one
; iteration. Only a loop with an update or a trailing test needs to track
; its first iteration. Only jumps need a per-iteration continue target.
(define (ji-for-loop s outer ret layout carry cbox)
  (let ((test (get s 3)) (update (get s 4)) (body (get s 5))
        (post (= (get s 1) "DoWhile")) (jumps (ji-stmt-transfer? body #t))
        (last (cell ES-UNDEF "%fl" #t)) (first (cell #t "%first" #t)))
    (ji-last-reset)
    (with-break (fn (k)
      (while #t
        (let ((iter-env (ji-for-restore layout carry outer)))
          (if (and update (not (cell-get first))) (ji-expr update iter-env))
          (if (and test (not (and post (cell-get first)))
                   (not (es-to-bool (ji-expr test iter-env))))
              (throw k nil))
          (if (or update post) (cell-set! first #f))
          (js-tick)
          (if jumps
              (do (with-break (fn (c)
                    (ji-set-if! cbox c)
                    (ji-last-reset)
                    (cell-set! last (ji-stmt body iter-env ret k c nil))))
                  (ji-last-drain last))
              (cell-set! last (ji-stmt body iter-env ret k nil nil)))
          (ji-for-save iter-env carry)))))
    (if jumps (ji-last-drain last))
    (cell-get last)))

; Catch parameters precede the block's own lexical declarations.
; A simple identifier allows var redeclarations. Patterns bind lexical
; names, all in the TDZ before defaults or computed keys are evaluated.
(define (ji-catch-layout s)
  (or (get s "layout") (ji-lex-names-pat (get s 3) nil #f)))

(define (ji-catch-env s env err)
  (let ((pat (get s 3)))
    (if (not pat) env
        (let ((layout (ji-catch-layout s))
              (scope (ji-bind-layout layout env (= (kind pat) "table") nil)))
          (ji-pattern pat (es-normalize-err err) scope layout nil #f)
          scope))))

(define (ji-loop-body left body val env ret k c)
  (let ((scope (ji-loop-var-env left env)))
    (ji-init-loop-var left val scope)
    (ji-stmt body scope ret k c nil)))

; Both loops evaluate the RHS in the head's TDZ. Only for-in permits
; a var initializer. Iterator closing belongs exclusively to for-of.
(define (ji-for-each s env ret cbox)
  (let ((left (ji-loop-head (get s 2))) (body (get s 4))
        (keys? (= (get s 1) "ForIn")) (async (= (get s 5) 1))
        (last (cell ES-UNDEF "%loop" #t)))
    (if (and keys? (= (get left 1) "VarDecl") (= (get left 2) "var"))
        (ji-init-decls (get left 3) 1 env "var" #f #f))
    (let ((source (ji-expr (get s 3) (ji-loop-var-env left env))))
      (if (= (get left 1) "WebCompatCallTarget")
          (do (ji-expr (get left 2) env)
              (es-throw-ref-error "Invalid left-hand side in assignment"))
      (if keys?
          (if (not (es-nullish? source))
              (let ((keys (es-for-in-keys source)) (i (cell 0 "%fi" #t)) (n (es-arr-len keys)))
                (ji-last-reset)
                (with-break (fn (k)
                  (while (< (cell-get i) n)
                    (js-tick)
                    (let ((key (es-arg keys (cell-get i))))
                      (cell-set! i (+ (cell-get i) 1))
                      (if (or (not (es-object-or-fn? source)) (es-in key source))
                          (with-break (fn (c)
                            (ji-set-if! cbox c)
                            (ji-last-reset)
                            (cell-set! last (ji-loop-body left body key env ret k c)))))))))
                (ji-last-drain last)))
          (let ((rec (ji-iter-open source async)))
            (let-values ((ok res) (pcall (fn ()
              (ji-last-reset)
              (with-break (fn (k)
                (while (not (rawget rec "done"))
                  (js-tick)
                  (let ((val (if async (ji-async-iter-step rec) (ji-iter-step rec #t))))
                    (if (not (rawget rec "done"))
                        (with-break (fn (c)
                          (ji-set-if! cbox c)
                          (if (ji-using-decl? left)
                              (let ((items (es-arr-new)) (dc (cell items JI-DISPOSE #t)))
                                (let-values ((iok ires) (pcall (fn ()
                                  (cell-set! last (ji-loop-body left body val (list JI-DISPOSE dc env) ret k c)))))
                                  (ji-dispose-scope items (not iok) ires)))
                              (cell-set! last (ji-loop-body left body val env ret k c))))))))))
              (ji-last-drain last))))
              (if (not (rawget rec "done"))
                  (if (or ok (ji-is-control-unwind? res))
                      (ji-iter-close rec async)
                      (pcall (fn () (ji-iter-close rec async)))))
              (if (not ok) (fail res)))))))
    (cell-get last)))

(define (ji-async-iter-step rec)
  (let-values ((ok res) (pcall (fn () (ji-await-val (es-fn-call (rawget rec "next") (rawget rec "it") (es-arr-new))))))
    (if (not ok) (do (rawset rec "done" #t) (fail res)))
    (if (not (es-object-or-fn? res))
        (do (rawset rec "done" #t) (es-throw-type-error "Iterator result is not an object"))
        (if (es-to-bool (es-obj-get res "done"))
            (do (rawset rec "done" #t) ES-UNDEF)
            (ji-await-val (es-obj-get res "value"))))))

; The RHS and every iteration use one layout but fresh cells. Prepare
; unaddressed heads here too, including those in generator step plans.
(define (ji-loop-head left)
  (if (and (= (get left 1) "VarDecl") (not (= (get left 2) "var")) (not (get left "layout")))
      (assoc (list "VarDecl" (get left 2) (get left 3)) "layout" (ji-for-layout left))
      left))

(define (ji-loop-var-env left env)
  (let ((layout (get left "layout")))
    (if layout (ji-bind-layout layout env #t nil) env)))

(define (ji-init-loop-var left val env)
  (if (= (get left 1) "VarDecl")
      (let ((vkind (get left 2)) (pat (get (get (get left 3) 1) 2)))
        (if (= vkind "var")
            (ji-pattern pat val env "assign" nil #f)
            (do (ji-register-resource vkind val env)
                (ji-pattern pat val env (get left "layout") nil #f))))
      (ji-pattern left val env "assign" nil #f)))

; All switch clauses share one lexical environment.
(define (ji-hoist-cases-lex cases i acc block)
  (if (> i (len cases)) acc
      (let ((stmts (get (get cases i) 3)))
        (ji-hoist-cases-lex cases (+ i 1)
          (ji-lex-names-stmts stmts 1 acc block) block))))

; Resumed declarations and iteration heads register resources just as
; ordinary declarations do, once the initializer has produced a value.
(define (ji-register-resource vkind val env)
  (if (or (= vkind "using") (= vkind "await using"))
      (ji-register-dispose env val (= vkind "await using"))))

(define (ji-switch-body val cases senv ret cont layout)
  (ji-init-block-fns layout 0 senv)
  (let ((match-idx (ji-switch-find val cases 1 0 senv)))
    (cond ((= match-idx 0) ES-UNDEF)
          ; A switch without break or continue needs no completion table
          ; or escape handlers. Returns already target the enclosing call.
          ((not (ji-cases-transfer? cases 1 #t))
           (ji-last-reset)
           (ji-switch-run cases 1 match-idx senv ret nil nil ES-UNDEF layout))
          (else
           (let ((result (table)))
             (ji-last-reset)
             (with-break (fn (c2)
               (rawset result "continue" #t)
               (with-break (fn (k)
                 (rawset result "value"
                   (ji-switch-run cases 1 match-idx senv ret k (if cont c2 nil) ES-UNDEF layout))
                 (rawset result "normal" #t)))
               (rawset result "continue" #f)))
             ; A jump bypasses the normal return, including inside a block.
             ; The statement walker saved the last completion before the jump.
             (cond ((rawget result "continue") (throw cont nil))
                   ((rawget result "normal") (rawget result "value"))
                   ((rawget JI-LAST-BOX "has") (ji-last-reset) (rawget JI-LAST-BOX "v"))
                   (else ES-UNDEF)))))))

(define (ji-switch s env ret cont)
  (let ((val (ji-expr (get s 2) env)) (cases (get s 3))
        (layout (or (get s "layout") (ji-hoist-cases-lex cases 1 nil #t))))
    (ji-switch-body val cases (ji-enter-lex layout env #t) ret cont layout)))

(define (ji-switch-find val cases i def-idx env)
  (if (> i (len cases)) def-idx
      (let ((t (get (get cases i) 2)))
        (cond ((not t) (ji-switch-find val cases (+ i 1) i env))
              ((es-strict-eq val (ji-expr t env)) i)
              (else (ji-switch-find val cases (+ i 1) def-idx env))))))

; Clauses share a lexical scope. Carry the completion through empty
; statements and fallthrough without entering a fresh block per clause.
(define (ji-switch-run cases i match-idx env ret brk cont last layout)
  (if (> i (len cases)) last
      (let ((next (if (>= i match-idx)
                      (ji-stmts-inner (get (get cases i) 3) 1 env ret brk cont last #f layout)
                      last)))
        (ji-switch-run cases (+ i 1) match-idx env ret brk cont next layout))))

; The presence of a finalizer is a syntax fact even when its closure
; captures runtime cells. A bare catch only has to preserve unwinding.
(define (ji-try-fin has-finally finish is-unwind)
  (if has-finally
      (let ((ph (rawget JI-LAST-BOX "has")) (pv (rawget JI-LAST-BOX "v")))
        (let-values ((fok fres) (pcall finish))
          (if fok
              (if (and is-unwind (not ph))
                  (do (rawset JI-LAST-BOX "has" #t) (rawset JI-LAST-BOX "v" ES-UNDEF))
                  (do (rawset JI-LAST-BOX "has" ph) (rawset JI-LAST-BOX "v" pv)))
              (if (and (ji-is-control-unwind? fres) (not (rawget JI-LAST-BOX "has")))
                  (do (rawset JI-LAST-BOX "has" #t) (rawset JI-LAST-BOX "v" ES-UNDEF))))
          (if (not fok) (fail fres))))
      (if (and is-unwind (not (rawget JI-LAST-BOX "has")))
          (do (rawset JI-LAST-BOX "has" #t) (rawset JI-LAST-BOX "v" ES-UNDEF)))))

(define (ji-try-complete has-finally finish ok res)
  (ji-try-fin has-finally finish (and (not ok) (ji-is-control-unwind? res)))
  (if ok res (fail res)))

(define (ji-protected-env env) (list JI-TCO-OK "n" env))

(define (ji-try s env ret brk cont)
  (let ((body (get s 2)) (catch-body (get s 4)) (finally-body (get s 5))
        (has-finally (not (= finally-body nil)))
        ; Block tail calls only while this try still has work to do.
        ; The finalizer and a catch without a finalizer inherit the caller.
        (protected (ji-protected-env env)))
    (let ((finish (if has-finally
                      (fn () (ji-last-reset) (ji-stmts finally-body 1 env ret brk cont ES-UNDEF #f))
                      nil)))
      (let-values ((ok res) (pcall (fn () (ji-stmts body 1 protected ret brk cont ES-UNDEF #f))))
        (if (and catch-body (not ok) (not (ji-is-control-unwind? res)))
            (let-values ((cok cres) (pcall (fn ()
              (ji-stmts catch-body 1 (ji-catch-env s (if has-finally protected env) res) ret brk cont ES-UNDEF #f))))
              (ji-try-complete has-finally finish cok cres))
            (ji-try-complete has-finally finish ok res))))))

; ---- destructuring patterns ----

(define (ji-is-anon-fn-expr e)
  (and (= (kind e) "table")
       (let ((tag (get e 1)))
         (or (= tag "Arrow")
             (and (= tag "FuncExpr") (not (get e 2)))
             (and (= tag "Class") (not (get e 2)))))))

(define (ji-fn-name-from-key key prefix)
  (let ((base (cond ((= (kind key) "string") key)
                    ((es-sym? key)
                     (let ((d (rawget key ES-SYM-DESC)))
                       (if (or (es-undef? d) (= d nil)) "" (.. "[" d "]"))))
                    (else #f))))
    (if base (if prefix (.. prefix base) base) #f)))

(define (ji-set-fn-name v init-expr name)
  (if (and init-expr name (= (kind name) "string") (ji-is-anon-fn-expr init-expr) (es-object-or-fn? v))
      (let ((cur (rawget v "name")) (descs (es-ensure-descs v)))
        (let ((ed (rawget descs "name")))
          (if (and (or (= cur nil) (= cur "")) (or (es-nil? ed) (not (es-desc-is-accessor? ed))))
              (let ((nd (table)))
                (rawset nd "value" name) (rawset nd "writable" #f)
                (rawset nd "enumerable" #f) (rawset nd "configurable" #t)
                (rawset descs "name" nd) (rawset v "name" name)))))))

; Layout and environment have the same prefix. Compare syntax names
; while specializing, leaving only a fixed path to each declaration cell.
(define (ji-layout-cell layout env name)
  (let ((depth (ji-layout-index layout name 0)))
    (if depth (get (ji-frame-at depth env) 2))))

; Reuse the full layout at every leaf, including nested defaults.
(define (ji-iter-open val is-async)
  (if (es-nullish? val)
      (es-throw-type-error (if is-async "Value is not async iterable" "Cannot destructure null or undefined"))
      (let ((af (if is-async (es-obj-get val (es-well-known-sym "asyncIterator")) ES-UNDEF)))
        (let ((from-sync (and is-async (es-nullish? af)))
              (it-fn (if (and is-async (not (es-nullish? af))) af (es-obj-get val (es-well-known-sym "iterator")))))
          (if (not (es-fn? it-fn))
              (es-throw-type-error (if is-async "Value is not async iterable" "Value is not iterable"))
              (let ((raw-it (es-fn-call it-fn val (es-arr-new))))
                (if (not (es-object-or-fn? raw-it))
                    (es-throw-type-error "Iterator result is not an object")
                    (let ((maker (rawget ES-R "make-async-from-sync-iter")))
                      (let ((it (if (and from-sync (es-fn? maker)) (maker raw-it) raw-it)) (rec (table)))
                        (rawset rec "it" it) (rawset rec "next" (es-obj-get it "next")) (rawset rec "done" #f) rec)))))))))

(define (ji-iter-step rec read-value)
  (if (rawget rec "done")
      ES-UNDEF
      (let-values ((ok res) (pcall (fn () (es-fn-call (rawget rec "next") (rawget rec "it") (es-arr-new)))))
        (if (not ok) (do (rawset rec "done" #t) (fail res)))
        (if (not (es-object-or-fn? res))
            (do (rawset rec "done" #t)
                (es-throw-type-error "Iterator result is not an object"))
            (let-values ((ok2 v) (pcall (fn ()
                                   (if (es-to-bool (es-obj-get res "done"))
                                       (do (rawset rec "done" #t) ES-UNDEF)
                                       (if read-value (es-obj-get res "value") ES-UNDEF)))))
              (if ok2 v (do (rawset rec "done" #t) (fail v))))))))

(define (ji-iter-close rec is-async)
  (if (not (rawget rec "done"))
      (let ((it (rawget rec "it")))
        (rawset rec "done" #t)
        (let ((ret-fn (es-obj-get it "return")))
          (if (not (es-nullish? ret-fn))
              (if (not (es-fn? ret-fn))
                  (es-throw-type-error "Iterator return is not callable")
                  (let ((raw-rr (es-fn-call ret-fn it (es-arr-new))))
                    (let ((rr (if is-async (ji-await-val raw-rr) raw-rr)))
                      (if (not (es-object-or-fn? rr))
                          (es-throw-type-error "Iterator result is not an object"))))))))))

(define (ji-iter-close-quiet rec)
  (if (not (rawget rec "done"))
      (pcall (fn () (ji-iter-close rec #f)))))

(define (ji-iter-rest rec)
  (let ((out (es-arr-new)))
    (while (not (rawget rec "done"))
      (js-tick)
      (let ((v (ji-iter-step rec #t)))
        (if (not (rawget rec "done"))
            (es-arr-push out v))))
    out))

; A top-level source is already evaluated. Nested array and object patterns
; defer the read so an assignment resolves its reference before the getter
; or iterator step. Binding initialization never resolves a write reference.
(define (ji-pattern-value source deferred init env name)
  (let ((raw (if deferred (source) source)))
    (if (and init (es-undef? raw))
        (let ((v (ji-expr init env)))
          (if name (ji-set-fn-name v init name))
          v)
        raw)))

(define (ji-pattern target source env mode init deferred)
  (let ((tag (if (= (kind target) "table") (get target 1) nil)))
    (cond ((not target) nil)
          ((or (= tag "DefaultTarget") (= tag "DefaultPat"))
           (ji-pattern (get target 2) source env mode (get target 3) deferred))
          ((or (= tag "Ident") (= (kind target) "string"))
           (let ((name (if tag (get target 2) target))
                 (ref (if (= mode "assign") (ji-resolve-write env name)))
                 (v (ji-pattern-value source deferred init env name)))
             (cond ((= mode "assign") (ji-put-ref ref name v env))
                   ((= mode "script") (es-global-lex-init name v))
                   ((= (kind mode) "table") (ji-set-if! (ji-layout-cell mode env name) v))
                   (else (ji-set-if! (ji-lookup-local env name) v)))))
          ((= tag "Member")
           (let ((base (get target 2)))
             (if (= (get base 1) "Super")
                 (let ((sr (ji-super-ref target env)))
                   (ji-super-put sr (ji-pattern-value source deferred init env nil)))
                 (let ((obj (ji-expr base env))
                       (key (if (= (get target 4) 1) (ji-expr (get target 3) env) (get target 3))))
                   (ji-member-set obj key target (ji-pattern-value source deferred init env nil) env)))))
          (else
           (let ((v (ji-pattern-value source deferred init env nil)))
             (cond ((or (= tag "ArrPat") (= tag "ArrTarget"))
                    (ji-arr-pat-walk (get target 2) 1 (get target 3) (ji-iter-open v #f) env mode))
                   ((or (= tag "ObjPat") (= tag "ObjTarget"))
                    (if (es-nullish? v)
                        (es-throw-type-error "Cannot destructure null or undefined")
                        (ji-obj-pat-walk (get target 2) 1 (get target 3) v env nil mode)))))))))

; Elisions advance the iterator without accessing the value property.
; Assignment resolves a reference before the step. Binding initialization
; receives the value first. Both close on abrupt completion.
(define (ji-arr-pat-walk elems i rest rec env mode)
  (let ((end (> i (len elems))) (target (if end rest (get elems i))))
    (cond ((and end (not rest)) (ji-iter-close rec #f))
          (else
           (let-values ((ok res) (pcall (fn ()
             (if target
                 (ji-pattern target (fn () (if end (ji-iter-rest rec) (ji-iter-step rec #t))) env mode nil #t)
                 (ji-iter-step rec #f)))))
             (if (not ok)
                 (do (if (and (= mode "assign") (ji-is-control-unwind? res))
                         (let ((rep (ji-gen-cursor (ic-lookup env JI-GEN)))) (if rep (rawset rep "yclose" rec)))
                         (ji-iter-close-quiet rec))
                     (fail res)))
             (if (not end) (ji-arr-pat-walk elems (+ i 1) rest rec env mode)))))))

; Rest exclusions are runtime property keys, including symbols. Store the
; converted keys once and skip building a set when there is no rest binding.
(define (ji-exclude-key rest excluded key)
  (if rest (assoc (or excluded (table)) key #t) nil))

(define (ji-copy-data-props-loop out src excluded ks i n)
  (if (< i n)
      (do (js-tick)
          (let ((k (es-arg ks i)))
            (if (not (and excluded (get excluded k)))
                (let ((d (es-get-own-desc src k)))
                  (if (and (not (= d nil)) (not (= (rawget d "enumerable") #f)))
                      (es-def-enum out k (es-obj-get src k))))))
          (ji-copy-data-props-loop out src excluded ks (+ i 1) n))))

(define (ji-copy-data-props out src excluded)
  (if (not (es-nullish? src))
      (let ((o (if (es-object-or-fn? src) src (es-to-object src))))
        (let ((ks (es-own-keys o #t #t)))
          (ji-copy-data-props-loop out o excluded ks 0 (es-arr-len ks))))))

(define (ji-obj-rest obj excluded)
  (let ((out (es-obj-new)))
    (ji-copy-data-props out obj excluded)
    out))

(define (ji-obj-pat-walk props i rest obj env excluded mode)
  (if (> i (len props))
      (if rest (ji-pattern rest (fn () (ji-obj-rest obj excluded)) env mode nil #t))
      (let ((p (get props i)) (key (ji-property-name (get p 2) (get p 4) env)))
        (ji-pattern (get p 3) (fn () (es-obj-get obj key)) env mode (get p 5) #t)
        (ji-obj-pat-walk props (+ i 1) rest obj env (ji-exclude-key rest excluded key) mode))))

; ---- expressions ----

; Every operation sees the result of its predecessor before evaluating
; its RHS. This preserves coercion order and floating-point grouping.
(define (ji-bin-steps steps value env)
  (if (= (get steps 1) "BinStep")
      (es-binop (get steps 2) value (ji-expr (get steps 3) env))
      (ji-bin-steps (get steps 3) (ji-bin-steps (get steps 2) value env) env)))

(define (ji-expr e env)
  (let ((tag (get e 1)))
    (cond ((= tag "Num") (get e 2))
          ((= tag "BigInt") (es-bigint-new (get e 2)))
          ((= tag "RegExp") (es-regexp-new (get e 2) (get e 3)))
          ((= tag "Str") (get e 2))
          ((= tag "Bool") (= (get e 2) 1))
          ((= tag "Null") ES-NULL)
          ((= tag "Hole") ES-UNDEF)
          ((= tag "CellSlot")
           (let ((tc (get (ji-frame-at (get e 2) env) 2))) (cell-get tc)))
          ((= tag "This") (ji-this-value env))
          ((= tag "Meta")
           (cond ((= (get e 2) "new.target")
                  (let ((nc (ic-lookup env JI-NEW-TARGET)))
                    (if nc (cell-get nc) ES-UNDEF)))
                 ((= (get e 2) "import.meta")
                  (let ((mbc (ic-lookup env JI-MOD-BOX)))
                    (let ((mb (if mbc (cell-get mbc) nil)))
                      (if (es-tbl? mb)
                          (let ((im (rawget mb "import-meta")))
                            (if (es-tbl? im) im
                                (let ((o (es-obj-new-proto ES-NULL)))
                                  (rawset mb "import-meta" o)
                                  o)))
                          (es-obj-new-proto ES-NULL)))))
                 (else ES-UNDEF)))
          ((= tag "Ident")
           (let ((depth (get e "depth")) (name (get e 2)))
             (if depth (ji-read-cell (get (ji-frame-at depth env) 2) name)
                 (ji-read-ref (ji-ident-binding e env) name))))
          ((= tag "Unary") (ji-unary (get e 2) (get e 3) env))
          ((= tag "BinaryChain")
           (ji-bin-steps (get e 3) (ji-expr (get e 2) env) env))
          ((= tag "Binary")
           (let ((op (get e 2)) (lhs (get e 3)) (rhs (get e 4)))
             (if (and (= op "in") (= (get lhs 1) "PrivStr"))
                 (let ((tok (ji-private-token lhs env (get lhs 2))))
                   (if tok
                       (let ((obj (ji-expr rhs env)))
                         (if (not (es-object-or-fn? obj))
                             (es-throw-type-error "Cannot use 'in' operator to search for private name in primitive")
                             (let ((bag (ji-priv-bag obj #f)))
                               (and (es-tbl? bag) (not (= (rawget bag tok) nil))))))
                       (es-binop op (get lhs 2) (ji-expr rhs env))))
                 (es-binop op (ji-expr lhs env) (ji-expr rhs env)))))
          ((= tag "Logical") (ji-logical (get e 2) (get e 3) (get e 4) env))
          ((= tag "Cond") (if (es-to-bool (ji-expr (get e 2) env)) (ji-expr (get e 3) env) (ji-expr (get e 4) env)))
          ((= tag "Assign") (ji-assign (get e 2) (get e 3) (get e 4) env))
          ((= tag "Update") (ji-update (get e 2) (get e 3) (get e 4) env))
          ((or (= tag "Call") (= tag "New")) (ji-call e env #f))
          ((= tag "FuncExpr")
           (let ((name (get e 2)))
             (if name
                 (let ((c (cell ES-UNDEF name #t)))
                   (let ((f (ji-make-func e (list name c env "named-function") nil))) (cell-set! c f) f))
                 (ji-make-func e env (get e "outer")))))
          ((= tag "GenSaved")
           (let ((rep (ji-gen-cursor (ic-lookup env JI-GEN)))
                 (i (rawget rep "i")) (vals (rawget rep "vals")))
             (rawset rep "i" (+ i 1))
             (if (< i (es-arr-len vals)) (es-arg vals i)
                 (let ((v (ji-expr (get e 2) env)))
                   (es-arr-push vals v)
                   v))))
          ((= tag "Chain")
           (let ((v (ji-chain (get e 2) env "value"))) (if (= v nil) ES-UNDEF v)))
          ((= tag "Await") (ji-await-val (ji-expr (get e 2) env)))
          ((= tag "TagTmpl")
           (let ((g (es-global)))
             (let ((cache (let ((tc (rawget g "%tmpl-cache")))
                            (if (es-tbl? tc) tc (let ((nt (table))) (rawset g "%tmpl-cache" nt) nt)))))
               (let ((cached (rawget cache e)))
                 (if (not (es-nil? cached))
                     cached
                     (let ((cooked (ji-expr (get e 2) env))
                           (raw (ji-expr (get e 3) env))
                           (obj (es-global-get "Object")))
                       (let ((fraw (es-fn-call (es-obj-get obj "freeze") obj (es-args-1 raw)))
                             (desc (es-obj-new)))
                         (es-obj-set desc "value" fraw)
                         (es-fn-call (es-obj-get obj "defineProperty") obj (es-args-3 cooked "raw" desc))
                         (es-fn-call (es-obj-get obj "freeze") obj (es-args-1 cooked))
                         (rawset cache e cooked)
                         cooked)))))))
          ((= tag "ImportExpr")
           (let ((sv (ji-expr (get e 2) env))
                 (oe (get e 3))
                 (is-defer (= (get e 4) 1))
                 (is-source (= (get e 5) 1))
                 (f (if ES-R (rawget ES-R "%dyn-import") nil)))
             (let ((ov (if oe (ji-expr oe env) ES-UNDEF)))
               (if f
                   (let ((mbc (ic-lookup env JI-MOD-BOX))) (f sv (if mbc (cell-get mbc) nil) ov is-defer is-source))
                   (es-promise-reject (es-make-error "SyntaxError" "Dynamic import not supported"))))))
          ((= tag "Yield")
           (let ((raw-v (if (get e 2) (ji-expr (get e 2) env) ES-UNDEF))
                 (gc (ic-lookup env JI-GEN)) (rep (ji-gen-cursor gc)) (agc (ic-lookup env JI-ASYNC-GEN)))
             (let ((v (if (and agc (not (= (get e 3) 1))) (ji-await-val raw-v) raw-v)))
               (if (and rep (not (= (get e 3) 1)))
                   (let ((yi (rawget rep "i")) (yv (rawget rep "vals")))
                     (if (< yi (es-arr-len yv))
                         (do (rawset rep "i" (+ yi 1)) (es-arg yv yi))
                         (do (rawset rep "v" v) (rawset rep "y" #t) (throw (rawget rep "k") nil))))
                   (do (if gc
                           (let ((buf (cell-get gc)))
                             (cond ((and agc (= (get e 3) 1))
                                    (let ((rec (ji-iter-open v #t)))
                                      (while (not (rawget rec "done"))
                                        (js-tick)
                                        (let ((iv (ji-async-iter-step rec))) (if (not (rawget rec "done")) (es-arr-push buf iv))))))
                                   ((= (get e 3) 1)
                                    (let ((items (es-to-iterable-arr v))) (es-arr-copy-into buf items 0 (es-arr-len items))))
                                   (else (es-arr-push buf v)))))
                       v)))))
          ((= tag "Arrow")
           (let ((f (ji-make-arrow (get e 2) (get e 3) (get e 4) env (= (get e 5) 1) (get e "outer"))))
             (let ((src (get e 6)))
               (if (es-str? src) (rawset f "[[SourceText]]" src)))
             f))
          ((= tag "Class") (ji-class e env))
          ((= tag "Object") (ji-obj (get e 2) env))
          ((= tag "Array") (ji-arr (get e 2) env))
          ((= tag "Template") (ji-tmpl (get e 2) 1 env ""))
          ((= tag "Super") (let ((tc (ic-lookup env JI-THIS))) (if tc (es-get-proto (cell-get tc)) ES-UNDEF)))
          ((= tag "Member")
           (let ((target (get e 2)))
             (if (= (get target 1) "Super")
                 (ji-super-get (ji-super-ref e env))
                 (let ((obj (ji-expr target env)))
                   (if (and (= (get e 5) 1) (es-nullish? obj)) (ji-chain-short env))
                   (ji-read-member obj e env)))))
          ((= tag "Seq") (ji-seq (get e 2) 1 env #f))
          (else (es-throw-syntax-error (.. "unsupported expr " tag))))))

(define (ji-fn-length params i)
  (if (> i (len params))
      (- i 1)
      (let ((p (get params i)))
        (if (and (= (kind p) "table") (or (= (get p 1) "DefaultPat") (= (get p 1) "Rest")))
            (- i 1)
            (ji-fn-length params (+ i 1))))))

(define (ji-await-val v)
  (cond ((and (es-tbl? v) (not (= (rawget v "[[PromiseState]]") nil)))
         (if (= (rawget v "[[PromiseState]]") "pending")
             (let ((drain (rawget ES-R "drain-jobs")) (was-draining (rawget ES-R "draining-jobs")))
               (if (es-fn? drain)
                   (do (if was-draining (rawset ES-R "draining-jobs" #f))
                       (let-values ((ok err) (pcall drain))
                         (if was-draining (rawset ES-R "draining-jobs" #t))
                         (if (not ok) (fail err)))))
               (when (and (= (rawget v "[[PromiseState]]") "pending") (es-tbl? ES-R) (not (es-nil? (rawget ES-R "async-waiters"))))
                 (es-ta-poll-promise v))))
         (let ((st2 (rawget v "[[PromiseState]]")))
           (cond ((= st2 "fulfilled") (rawget v "[[PromiseResult]]"))
                 ((= st2 "rejected") (fail (es-err-wrap (rawget v "[[PromiseResult]]"))))
                 (else v))))
        ((and (es-tbl? v) (not (es-nullish? v)))
         (let ((then-fn (es-obj-get v "then")))
           (if (es-fn? then-fn)
               (let ((box (table)) (ta (es-arr-new)))
                 (rawset box "settled" #f) (rawset box "ok" #t) (rawset box "v" ES-UNDEF)
                 (let ((mk (fn (okv) (es-fn-wrap-native (fn (t a)
                             (if (not (rawget box "settled"))
                                 (do (rawset box "settled" #t) (rawset box "ok" okv) (rawset box "v" (es-arg a 0))))
                             ES-UNDEF) "" 1))))
                   (es-arr-push ta (mk #t)) (es-arr-push ta (mk #f)) (es-fn-call then-fn v ta))
                 (if (rawget box "settled")
                     (if (rawget box "ok")
                         (let ((nv (rawget box "v"))) (if (= nv v) v (do (js-tick) (ji-await-val nv))))
                         (fail (es-err-wrap (rawget box "v"))))
                     v))
               v)))
        (else v)))

; The Chain wrapper installs the target just above the enclosing
; environment. Its member and call segments share that exact frame,
; and a nested Chain installs a fresh one before evaluating its segments.
(define (ji-chain-short env)
  (let ((ck (get env 2))) (throw ck nil)))

; A short-circuited chain returns nil, distinct from every JS value.
; Deletion needs the property reference. A grouped method call needs
; both the value and receiver. Neither should read a property twice.
(define (ji-chain inner env mode)
  (with-break (fn (ck)
    (let ((cenv (list JI-CHAIN-BRK ck env)))
      (cond ((= mode "value") (ji-expr inner cenv))
            ((not (= (get inner 1) "Member")) (ji-expr inner cenv) #t)
            (else
             (let ((obj (ji-expr (get inner 2) cenv)))
               (if (and (= (get inner 5) 1) (es-nullish? obj)) (throw ck nil))
               (if (= mode "delete")
                   (ji-delete-prop obj inner cenv)
                   (list (ji-read-member obj inner cenv) obj)))))))))

(define (ji-uninitialized-this)
  (es-throw-ref-error "Must call super constructor in derived class before accessing 'this' or returning from derived constructor"))

(define (ji-this-value env)
  (let ((sc (ic-lookup env JI-SUPER-DONE)))
    (if (and sc (not (cell-get sc))) (ji-uninitialized-this)))
  (let ((tc (ic-lookup env JI-THIS)))
    (if tc (cell-get tc) (es-global))))

(define (ji-check-eval-param-conflict vars penv)
  (if vars
      (let ((name (get vars 1)))
        (if (ic-has? penv name)
            (es-throw-syntax-error (.. "Identifier '" name "' has already been declared")))
        (do (js-tick) (ji-check-eval-param-conflict (get vars 3) penv)))))

; Consult the binding itself so cloned loop cells and nested patterns
; cannot diverge from a separate list of conflict names.
(define (ji-check-eval-lex-conflict vars env)
  (if (and vars env)
      (let ((k (get env 1)) (mode (get env 4)))
        (cond ((or (= k JI-PARAMS) (= k JI-THIS)) nil)
              ((and (or (= mode "let") (= mode "const")) (ic-has? vars k))
               (es-throw-syntax-error (.. "Identifier '" k "' has already been declared")))
              (else (do (js-tick) (ji-check-eval-lex-conflict vars (get env 3))))))))

(define (ji-delete-prop obj member env)
  (let ((pk (ji-property-name (get member 3) (get member 4) env))
        (ok (if (and (= obj (es-global))
                     (let ((sv (rawget obj "[[JiVars]]")) (ds (es-get-descs obj)))
                       (and (es-tbl? sv) (rawget sv pk)
                            (or (= ds nil) (= (rawget ds pk) nil)))))
                #f
                (es-obj-delete obj pk))))
    (if (and (not ok) (ji-effective-strict (get member "strict") env))
        (es-throw-type-error (.. "Cannot delete property '" (es-to-str pk) "'")))
    ok))

(define (ji-unary op arg env)
  (cond ((= op "typeof")
         (if (and (= (get arg 1) "Ident") (not (get arg "depth")))
             (let ((name (get arg 2)))
               (let ((ref (ji-ident-binding arg env)))
                 (if ref (es-typeof (ji-read-ref ref name)) (es-typeof-global name))))
             (es-typeof (ji-expr arg env))))
        ((= op "delete")
         (cond ((= (get arg 1) "Chain")
                (let ((v (ji-chain (get arg 2) env "delete"))) (if (= v nil) #t v)))
               ((= (get arg 1) "Member")
                (if (= (get (get arg 2) 1) "Super")
                    (do (ji-super-ref arg env)
                        (es-throw-ref-error "Unsupported reference to 'super'"))
                    (let ((obj (ji-expr (get arg 2) env)))
                      (ji-delete-prop obj arg env))))
               ((and (= (get arg 1) "Ident") (get arg "depth")) #f)
               ((= (get arg 1) "Ident")
                (let ((name (get arg 2)))
                  (let ((ref (ji-ident-binding arg env)) (sv (rawget (es-global) "[[JiVars]]")))
                    (cond ((and ref (= (get ref 1) name)) #f)
                          (ref (es-obj-delete (get ref 2) name))
                          ((not (es-nil? (rawget (rawget ES-R "lex") name))) #f)
                          ((and (es-tbl? sv) (rawget sv name)) #f)
                          (else (es-obj-delete (es-global) name))))))
               (else (do (ji-expr arg env) #t))))
        ((= op "void") (do (ji-expr arg env) ES-UNDEF))
        ((= op "-")
         (let ((v (ji-expr arg env)))
           (if (and (es-num? v) (= v 0))
               (if (es-same-value v 0) (* -1.0 0.0) 0.0)
               (es-unop op v))))
        (else (es-unop op (ji-expr arg env)))))

(define (ji-logical op l r env)
  (let ((lv (ji-expr l env)))
    (cond ((= op "&&") (if (es-to-bool lv) (ji-expr r env) lv))
          ((= op "||") (if (es-to-bool lv) lv (ji-expr r env)))
          ((= op "??") (if (es-nullish? lv) (ji-expr r env) lv))
          (else (es-throw-syntax-error (.. "unknown logical op " op))))))

; The original arguments object remains the owner even if the local
; arguments binding has since been reassigned.
(define (ji-store-binding ref nv)
  (let ((c (get ref 2))) (cell-set! c nv))
  (if (= (get ref 4) "mapped")
      (es-arguments-update (get ref 5) (get ref 6) nv)))

(define (ji-read-cell c name)
  (let ((v (cell-get c)))
    (if (= v JI-TDZ)
        (es-throw-ref-error (.. "Cannot access '" name "' before initialization"))
        v)))

(define (ji-read-ref ref name)
  (cond ((or (not ref) (= ref JI-STRICT)) (es-global-get name))
        ((= ref JI-UNRESOLVED) (es-throw-ref-error (.. name " is not defined")))
        ((= (get ref 1) name) (ji-read-cell (get ref 2) name))
        ((and (= (get ref 1) JI-WITH) (not (es-in name (get ref 2))))
         (if (get ref 3) (es-throw-ref-error (.. name " is not defined")) ES-UNDEF))
        (else (es-obj-get (get ref 2) name))))

(define (ji-assign-cell ref name nv env)
  (let ((c (get ref 2)) (mode (get ref 4)))
    (ji-read-cell c name)
    (cond ((= mode "const") (es-throw-type-error "Assignment to constant variable."))
          ((= mode "named-function")
           (if (ic-has? env JI-STRICT) (es-throw-type-error "Assignment to constant variable.")))
          (else (ji-store-binding ref nv)))))

(define (ji-assign-name name nv env)
  (ji-put-ref (ji-resolve-write env name) name nv env))

; GetThisBinding precedes the computed key. The key expression can
; change the home object's prototype before GetSuperBase reads it.
(define (ji-super-ref target env)
  (let ((receiver (ji-this-value env))
        (key (if (= (get target 4) 1) (ji-expr (get target 3) env) (get target 3)))
        (home (ic-lookup env JI-HOME)))
    (list (es-get-proto (if home (cell-get home) (es-get-proto receiver)))
          receiver key (ji-effective-strict (get target "strict") env))))

(define (ji-super-get sr)
  (es-obj-get-recv (get sr 1) (get sr 3) (get sr 2)))

(define (ji-super-put sr value)
  (es-obj-set-recv (get sr 1) (get sr 3) value (get sr 2) (get sr 4))
  value)

(define (ji-logical-op? op) (or (= op "&&=") (= op "||=") (= op "??=")))
(define (ji-logical-keep? op old)
  (cond ((= op "&&=") (not (es-to-bool old)))
        ((= op "||=") (es-to-bool old))
        (else (not (es-nullish? old)))))

(define (ji-put-ref ref name rv env)
  (cond ((not ref) (ji-set-global name rv))
        ((= ref JI-UNRESOLVED) (es-throw-ref-error (.. name " is not defined")))
        ((= ref JI-STRICT)
         ; A global accessor can be inherited. Declaration checks only
         ; inspect own properties and cannot resolve these references.
         (if (not (es-global-lex-assign name rv))
             (let ((global (es-global)))
               (if (es-in name global)
                   (es-obj-set-with global name rv #t)
                   (es-throw-ref-error (.. name " is not defined"))))))
        ((= (get ref 1) name) (ji-assign-cell ref name rv env))
        (else
         (let ((obj (get ref 2)) (strict (get ref 3)))
           (if (and (= (get ref 1) JI-WITH) (not (es-in name obj)) strict)
               (es-throw-ref-error (.. name " is not defined"))
               (es-obj-set-with obj name rv strict)))))
  rv)

; Known slots are lexical or parameter cells. Only a dynamically
; resolved reference can denote an immutable named-function binding.
(define (ji-put-ident target ref name value env)
  (if (= (get target "depth") nil)
      (ji-put-ref ref name value env)
      (do (ji-assign-cell ref name value nil) value)))

(define (ji-read-target target ref name)
  (if (get target "depth") (ji-read-cell (get ref 2) name) (ji-read-ref ref name)))

(define (ji-assign op target val-expr env)
  (let ((ttag (get target 1)))
    (cond ((= ttag "Ident")
           (let ((name (get target 2)))
             (let ((ref (ji-ident-write-ref target env)))
               (cond ((= op "=")
                      (let ((rv (ji-expr val-expr env)))
                        (if (not (= (get target 3) 1)) (ji-set-fn-name rv val-expr name))
                        (ji-put-ident target ref name rv env)))
                     ((ji-logical-op? op)
                      (let ((old (ji-read-target target ref name)))
                        (if (ji-logical-keep? op old) old
                            (let ((rv (ji-expr val-expr env)))
                              (if (not (= (get target 3) 1)) (ji-set-fn-name rv val-expr name))
                              (ji-put-ident target ref name rv env)))))
                     (else
                      (let ((nv (es-assign-op op (ji-read-target target ref name) (ji-expr val-expr env))))
                        (ji-put-ident target ref name nv env)))))))
          ((= ttag "Member")
           (let ((tn (get target 2)))
             (if (= (get tn 1) "Super")
                 (let ((sr (ji-super-ref target env)))
                   (if (= op "=")
                       (ji-super-put sr (ji-expr val-expr env))
                       (let ((old (ji-super-get sr)) (logical (ji-logical-op? op)))
                         (if (and logical (ji-logical-keep? op old)) old
                             (let ((rhs (ji-expr val-expr env)))
                               (ji-super-put sr (if logical rhs (es-assign-op op old rhs))))))))
                 (let ((obj (ji-expr tn env))
                       (raw-k (if (= (get target 4) 1) (ji-expr (get target 3) env) (get target 3))))
                   (if (= op "=")
                       (ji-member-set obj raw-k target (ji-expr val-expr env) env)
                       (let ((key (if (and (= (get target 4) 1) (not (es-nullish? obj))) (ji-prop-key raw-k) raw-k)))
                         (let ((old (ji-member-get obj key target env)))
                           (if (and (ji-logical-op? op) (ji-logical-keep? op old)) old
                               (ji-member-set obj key target
                                 (if (ji-logical-op? op) (ji-expr val-expr env) (es-assign-op op old (ji-expr val-expr env))) env)))))))))
          ((= ttag "WebCompatCallTarget")
           (ji-expr (get target 2) env)
           (es-throw-ref-error "Invalid left-hand side in assignment"))
          (else (let ((v (ji-expr val-expr env))) (ji-pattern target v env "assign" nil #f) v)))))

(define (ji-update op prefix target env)
  (let ((ttag (get target 1)))
    (cond ((= ttag "Ident")
           (let ((name (get target 2)))
             (let ((ref (ji-ident-write-ref target env)))
               (let ((old (es-to-numeric (ji-read-target target ref name))))
                 (let ((nv (es-update-val op old)))
                   (ji-put-ident target ref name nv env)
                   (if (= prefix 1) nv old))))))
          ((= ttag "Member")
           (let ((tn (get target 2)))
             (if (= (get tn 1) "Super")
                 (let ((sr (ji-super-ref target env)))
                   (let ((old (es-to-numeric (ji-super-get sr))))
                     (let ((nv (es-update-val op old)))
                       (ji-super-put sr nv)
                       (if (= prefix 1) nv old))))
                 (let ((obj (ji-expr tn env)) (raw-k (if (= (get target 4) 1) (ji-expr (get target 3) env) (get target 3))))
                   (let ((key (if (and (= (get target 4) 1) (not (es-nullish? obj))) (ji-prop-key raw-k) raw-k)))
                     (let ((old (es-to-numeric (ji-member-get obj key target env))))
                       (let ((nv (es-update-val op old)))
                         (ji-member-set obj key target nv env)
                         (if (= prefix 1) nv old))))))))
          ((= ttag "WebCompatCallTarget")
           (ji-expr (get target 2) env)
           (es-throw-ref-error "Invalid left-hand side in assignment"))
          (else (es-throw-syntax-error (.. "unsupported update target " ttag))))))

(define (ji-args args-node i out env)
  (if (> i (len args-node))
      out
      (let ((a (get args-node i)))
        (if (= (get a 1) "Spread")
            (let ((items (es-to-iterable-arr (ji-expr (get a 2) env))))
              (es-arr-copy-into out items 0 (es-arr-len items))
              (ji-args args-node (+ i 1) out env))
            (do (es-arr-push out (ji-expr a env))
                (ji-args args-node (+ i 1) out env))))))

; Eval checks var declarations and top-level functions against the same
; enclosing scopes. A nested block function owns a lexical binding.
(define (ji-eval-var-names stmts i names)
  (if (> i (len stmts)) names
      (let ((s (ji-unwrap-label (get stmts i))))
        (js-tick)
        (ji-eval-var-names stmts (+ i 1)
          (if (and (= (get s 1) "FuncDecl") (get s 2))
              (list (get s 2) #f names) names)))))

(define (ji-evars-set-all vars evb)
  (if vars
      (let ((k (get vars 1)))
        (if (= (rawget evb k) nil) (rawset evb k ES-UNDEF))
        (do (js-tick) (ji-evars-set-all (get vars 3) evb)))))

; A finite syntax walk is part of specialization. Charge the execution
; budget at the statement boundary, outside this static predicate.
(define (ji-ast-any-list node i want-yield)
  (if (> i (len node))
      #f
      (if (ji-ast-any? (get node i) want-yield)
          #t
          (ji-ast-any-list node (+ i 1) want-yield))))

(define (ji-ast-any? node want)
  (if (not (= (kind node) "table"))
      #f
      (let ((tag (get node 1)))
        (cond ((not (= (kind tag) "string")) (ji-ast-any-list node 1 want))
              ((= want #t)
               (cond ((= tag "Yield") #t)
                     ((or (= tag "FuncExpr") (= tag "FuncDecl") (= tag "Arrow")) #f)
                     (else (ji-ast-any-list node 1 #t))))
              (else
               (cond ((= tag "Ident") (= (get node 2) "arguments"))
                     ((or (= tag "FuncExpr") (= tag "FuncDecl")) #f)
                     (else (ji-ast-any-list node 1 #f))))))))

; An eval function can replace a var in this activation, never an
; outer binding or a parameter behind the body's own variable scope.
(define (ji-eval-var-ref env name)
  (if env
      (let ((key (get env 1)))
        (cond ((or (= key JI-PARAMS) (= key JI-EVARS) (= key JI-THIS)) nil)
              ((= key name) env)
              (else (ji-eval-var-ref (get env 3) name))))))

(define (ji-check-global-name name function non-ext gl)
  (if (and (es-tbl? gl) (not (= (rawget gl name) nil)))
      (es-throw-syntax-error (.. "Identifier '" name "' has already been declared")))
  (if (and non-ext (not (es-global-has name)))
      (es-throw-type-error (.. (if function "Cannot define function '" "Cannot define variable '")
                               name "', global object is not extensible")))
  (if function (ji-check-function-desc name (es-get-own-desc (es-global) name))))

(define (ji-check-global-vars vars non-ext gl)
  (if vars
      (do (js-tick)
          (ji-check-global-name (get vars 1) #f non-ext gl)
          (ji-check-global-vars (get vars 3) non-ext gl))))

(define (ji-check-global-fns stmts i non-ext gl)
  (if (<= i (len stmts))
      (let ((s (ji-unwrap-label (get stmts i))))
        (js-tick)
        (if (and (= (get s 1) "FuncDecl") (get s 2))
            (ji-check-global-name (get s 2) #t non-ext gl))
        (ji-check-global-fns stmts (+ i 1) non-ext gl))))

(define (ji-check-global-decls vars stmts)
  (let ((non-ext (rawequal (rawget (es-global) ES-EXT-KEY) #f))
        (gl (rawget ES-R "lex")))
    (ji-check-global-vars vars non-ext gl)
    (ji-check-global-fns stmts 1 non-ext gl)))

(define (ji-priv-decls-arr ks i n seen acc)
  (if (> i n) acc
      (do (js-tick)
          (let ((k (get ks i)))
            (if (and (js-str-starts-with k "#") (= (rawget seen k) nil))
                (do (rawset seen k #t)
                    (ji-priv-decls-arr ks (+ i 1) n seen (.. acc k ";")))
                (ji-priv-decls-arr ks (+ i 1) n seen acc))))))

(define (ji-priv-decls pmap seen acc)
  (if (not (es-tbl? pmap)) acc
      (let ((ks (rawget pmap "%keys")))
        (let ((acc2 (if (es-tbl? ks) (ji-priv-decls-arr ks 1 (len ks) seen acc) acc)))
          (let ((par (rawget pmap "%parent")))
            (if (es-tbl? par)
                (do (js-tick) (ji-priv-decls par seen acc2))
                acc2))))))

; Walk statement positions only. Nested functions own their escapes.
; A nested loop may conservatively retain a switch's jump handlers.
(define (ji-cases-transfer? cases i jumps)
  (if (> i (len cases)) #f
      (or (ji-stmts-transfer? (get (get cases i) 3) 1 jumps)
          (ji-cases-transfer? cases (+ i 1) jumps))))

(define (ji-stmt-transfer? s jumps)
  (if (not (= (kind s) "table")) #f
      (let ((tag (get s 1)))
        (cond ((= tag "Return") (not jumps))
              ((or (= tag "Break") (= tag "Continue")) jumps)
              ((= tag "Block") (ji-stmts-transfer? (get s 2) 1 jumps))
              ((= tag "If") (or (ji-stmt-transfer? (get s 3) jumps) (and (get s 4) (ji-stmt-transfer? (get s 4) jumps))))
              ((= tag "DoWhile") (ji-stmt-transfer? (get s 2) jumps))
              ((or (= tag "While") (= tag "With") (= tag "Labeled")) (ji-stmt-transfer? (get s 3) jumps))
              ((= tag "For") (ji-stmt-transfer? (get s 5) jumps))
              ((or (= tag "ForIn") (= tag "ForOf")) (ji-stmt-transfer? (get s 4) jumps))
              ((= tag "Switch") (ji-cases-transfer? (get s 3) 1 jumps))
              ((= tag "Try") (or (ji-stmts-transfer? (get s 2) 1 jumps) (and (get s 4) (ji-stmts-transfer? (get s 4) 1 jumps)) (and (get s 5) (ji-stmts-transfer? (get s 5) 1 jumps))))
              (else #f)))))

(define (ji-stmts-transfer? stmts i jumps)
  (if (> i (len stmts)) #f
      (or (ji-stmt-transfer? (get stmts i) jumps)
          (ji-stmts-transfer? stmts (+ i 1) jumps))))

(define (ji-eval-has-ctx? env target max-nt)
  (js-tick)
  (cond ((not env) #f)
        ((= (get env 1) target) #t)
        ((= (get env 1) JI-NEW-TARGET)
         (if (<= max-nt 0) #f (ji-eval-has-ctx? (get env 3) target (- max-nt 1))))
        (else (ji-eval-has-ctx? (get env 3) target max-nt))))

(define (ji-eval-parse v is-strict env)
  (let ((inf (ic-lookup env JI-IN-FIELD))
        (in-derived (ji-eval-has-ctx? env JI-SUPER-DONE 0))
        (in-home (ji-eval-has-ctx? env JI-HOME 1))
        (in-nt (not (not (ic-lookup env JI-NEW-TARGET))))
        (pc (ic-lookup env JI-PRIV-MAP)))
    (let ((in-field (and inf (cell-get inf)))
          (privs (if pc (ji-priv-decls (cell-get pc) (table) "") "")))
      (let ((need-cls (or (not (= privs "")) in-field in-derived in-home)))
        (if need-cls
            (let ((hdr (if in-derived "constructor() {\n" "m() {\n")))
              (let ((src (.. "class _ extends _ {\n" privs hdr v "\n}\n}")))
                (let ((pstmts (get (js-parse src #f) 2)))
                  (let ((cls (get (get pstmts 1) 2)))
                    (let ((body (if in-derived
                                    (get (get cls 4) 4)
                                    (let ((ms (get cls 5))) (get (get (get ms (len ms)) 4) 4)))))
                      (if (ji-stmts-transfer? body 1 #f)
                          (es-throw-syntax-error "Illegal return statement"))
                      body)))))
            (if in-nt
                (let ((src (.. (if is-strict "function _() {\n\"use strict\";\n" "function _() {\n") v "\n}")))
                  (let ((pstmts (get (js-parse src #f) 2)))
                    (let ((body (get (get pstmts 1) 4)))
                      (if (ji-stmts-transfer? body 1 #f)
                          (es-throw-syntax-error "Illegal return statement"))
                      body)))
                (get (js-parse (if is-strict (.. "\"use strict\";\n" v) v) #f) 2)))))))

; The current activation supplies strictness and captured bindings.
; Runtime input is a different program from the script being specialized.
; PerformEval parses once and checks declarations against the actual
; parameter names. An implicit arguments object is not a formal parameter.
(define (ji-direct-eval a env)
  (let ((v (es-arg a 0)))
    (if (es-str? v) (es-perform-eval v (ic-has? env JI-STRICT) env) v)))

(define (ji-super-this sr this-val super-cls)
  (if (not (es-object-or-fn? sr)) this-val
      (do (if (and (not (= sr this-val)) (es-object-or-fn? super-cls) (= (es-get-proto sr) (es-obj-get super-cls "prototype")))
              (es-set-proto sr (es-get-proto this-val)))
          sr)))

; Callee resolution, direct eval and argument evaluation are shared.
; Tail position changes only the final invocation for eligible calls.
(define (ji-call node env tail)
  (let ((callee (get node 2)) (args (get node 3)) (is-opt (get node 4)))
    (cond ((= (get node 1) "New")
           (let ((ctor (ji-expr callee env)))
             (es-new ctor (ji-args args 1 (es-arr-new) env))))
          ((= (get callee 1) "Super")
           (let ((sc (ic-lookup env JI-SUPER-DONE)) (tc (ic-lookup env JI-THIS)))
             (let ((this-val (if tc (cell-get tc) ES-UNDEF)))
               (let ((parent-ctor (let ((hc (ic-lookup env JI-HOME)))
                                    (es-get-proto (if hc (es-obj-get (cell-get hc) "constructor") (es-obj-get (es-get-proto this-val) "constructor")))))
                     (a (ji-args args 1 (es-arr-new) env)))
                 (if (or (not (es-fn? parent-ctor)) (rawequal (rawget parent-ctor ES-IS-CTOR) #f))
                     (es-throw-type-error "Super constructor is not a constructor"))
                 (let ((nc (ic-lookup env JI-NEW-TARGET)))
                   (let ((sr (es-fn-call-with-target parent-ctor this-val a (if nc (cell-get nc) ES-UNDEF))))
                     (if (and sc (cell-get sc)) (es-throw-ref-error "Super constructor may only be called once"))
                     (let ((eff-this (ji-super-this sr this-val parent-ctor)) (ifc (ic-lookup env JI-INIT-FIELDS)))
                       (if (and tc (not (= eff-this this-val))) (cell-set! tc eff-this))
                       (if sc (cell-set! sc #t))
                       (if ifc (let ((init-fn (cell-get ifc))) (if init-fn (init-fn eff-this))))
                       eff-this)))))))
          ((and (= (get callee 1) "Chain") (= (get (get callee 2) 1) "Member"))
           (let ((ref (ji-chain (get callee 2) env "call"))
                 (f (if ref (get ref 1) ES-UNDEF)))
             (if (and (= is-opt 1) (es-nullish? f)) (ji-chain-short env))
             (es-fn-call f (if ref (get ref 2) ES-UNDEF) (ji-args args 1 (es-arr-new) env))))
          ((= (get callee 1) "Member")
           (let ((target (get callee 2)) (is-super (= (get (get callee 2) 1) "Super")))
             (let ((sr (if is-super (ji-super-ref callee env)))
                   (obj (if is-super (get sr 2) (ji-expr target env))))
               (if (and (= (get callee 5) 1) (es-nullish? obj)) (ji-chain-short env))
               (let ((f (if is-super (ji-super-get sr) (ji-read-member obj callee env))))
                 (if (and (= is-opt 1) (es-nullish? f)) (ji-chain-short env))
                 (let ((a (ji-args args 1 (es-arr-new) env)))
                   (if (and tail (not is-super))
                       (es-tco-make f obj a)
                       (es-fn-call f obj a)))))))
          (else
           ; Only dynamic identifiers can acquire a receiver from with.
           (let ((is-id (and (= (get callee 1) "Ident") (not (get callee "depth")))))
             (let ((ref (if is-id (ji-ident-binding callee env) nil)))
               (let ((f (if is-id (ji-read-ref ref (get callee 2)) (ji-expr callee env))))
                 (if (and (= is-opt 1) (es-nullish? f)) (ji-chain-short env))
                 (let ((a (ji-args args 1 (es-arr-new) env)))
                   (if (and (js-direct-call? callee is-opt "eval") (rawequal f (rawget (es-global) ES-EVAL-KEY)))
                       (ji-direct-eval a env)
                       (let ((tv (if ref (if (= (get ref 1) JI-WITH) (get ref 2) ES-UNDEF) ES-UNDEF)))
                         (if (and tail (not (= (get callee 1) "Chain")))
                             (es-tco-make f tv a)
                             (es-fn-call f tv a))))))))))))

(define (ji-fn-strict? layout env outer)
  (or (get layout 7) (ji-effective-strict (ji-known-strict outer) env)))

; A strict directive establishes strictness even when the enclosing
; environment is unknown. An inherited marker has the same value.
(define (ji-fn-env layout env)
  (if (get layout 7) (list JI-STRICT #t env) env))

(define (ji-eff-this is-strict this-val)
  (cond (is-strict this-val)
        ((es-nullish? this-val) (es-global))
        ((es-object-or-fn? this-val) this-val)
        (else (es-to-object this-val))))

(define (ji-fn-finish code name params is-strict is-native)
  (let ((f ((if is-native es-fn-wrap-native es-fn-wrap) code (if name name "") (ji-fn-length params 1))))
    (if is-strict (rawset f "[[Strict]]" #t))
    f))

(define (ji-set-fn-proto f key)
  (let ((p (rawget ES-R key)))
    (if (not (= p nil)) (es-set-proto f p)))
  f)

(define (ji-async-iter-proto)
  (let ((ap (rawget ES-R "AsyncIterator.prototype")))
    (if (not (= ap nil))
        ap
        (let ((np (es-obj-new-proto (rawget ES-R "Object.prototype"))))
          (es-def-method np (es-well-known-sym "asyncIterator") (fn (t a) t) 0)
          (rawset ES-R "AsyncIterator.prototype" np)
          np))))

(define (ji-gen-base-proto is-async)
  (let ((k (if is-async "AsyncGenerator.prototype" "Generator.prototype")))
    (let ((p (rawget ES-R k)))
      (if (not (= p nil))
          p
          (let ((np (es-obj-new-proto (if is-async
                                          (ji-async-iter-proto)
                                          (let ((ip (rawget ES-R "Iterator.prototype")))
                                            (if (= ip nil) (rawget ES-R "Object.prototype") ip))))))
            (rawset ES-R k np)
            (es-def-ro-tag np (if is-async "AsyncGenerator" "Generator"))
            (let ((dispatch (fn (slot)
                              (fn (gt ga)
                                (let ((ops (if (es-tbl? gt) (rawget gt "[[GenOps]]") nil)))
                                  (if (and (es-tbl? ops) (rawequal (not (not (rawget ops "async"))) is-async))
                                      ((rawget ops slot) gt ga)
                                      (let ((err (es-make-error "TypeError" (.. (if is-async "AsyncGenerator.prototype." "Generator.prototype.") (.. slot " method called on incompatible receiver")))))
                                        (if is-async (es-promise-reject err) (fail (es-err-wrap err))))))))))
              (es-def-method np "next" (dispatch "next") 1)
              (es-def-method np "return" (dispatch "return") 1)
              (es-def-method np "throw" (dispatch "throw") 1))
            (let ((gfp (rawget ES-R (if is-async "AsyncGeneratorFunction.prototype" "GeneratorFunction.prototype"))))
              (if (not (= gfp nil))
                  (do (if (= (rawget gfp "prototype") nil)
                          (es-def-data-desc gfp "prototype" np #f #f #t))
                      (es-def-data-desc np "constructor" gfp #f #f #t))))
            np)))))

; ContainsExpression distinguishes defaults and computed property names
; from plain rest and destructuring, which also disable arguments mapping.
(define (ji-param-exprs? pat)
  (and (= (kind pat) "table")
       (let ((tag (get pat 1)))
         (cond ((= tag "DefaultPat") #t)
               ((= tag "PropPat") (or (= (get pat 4) 1) (ji-param-exprs? (get pat 3))))
               ((= tag "Rest") (ji-param-exprs? (get pat 2)))
               ((or (= tag "ObjPat") (= tag "ArrPat"))
                (or (ji-param-exprs-from? (get pat 2) 1) (ji-param-exprs? (get pat 3))))
               (else #f)))))

(define (ji-param-exprs-from? nodes i)
  (and (<= i (len nodes))
       (or (ji-param-exprs? (get nodes i)) (ji-param-exprs-from? nodes (+ i 1)))))

; A var in the body gets a fresh copy of a same-named parameter after
; initialization. A mere assignment still reaches the parameter itself.
; Record source depths in the initialized parameter frame. The implicit
; arguments binding sits below all formals, including those without copies.
(define (ji-body-copies names vars depth copy-args)
  (if names
      (let ((name (get names 1))
            (rest (ji-body-copies (get names 3) vars (+ depth 1) copy-args)))
        (if (ic-has? vars name) (list name depth rest) rest))
      (if copy-args (list "arguments" depth nil))))

; Keep syntax in the function's layout. Slots 4 to 7 are the body
; copies, body and parameter eval flags, and the strict directive.
; Slots 8 and 9 describe who installs the arguments binding and whether
; its object can be observed. Without parameter expressions a single
; eval object serves the invocation. Slot 10 holds the fresh body slots.
; Source blocks stay immutable, separate from this activation metadata.
(define (ji-activation-layout params body role)
  (let ((own-args (not (= role "arrow")))
        (layout (ji-param-layout params 1 nil #f))
        (names (get layout 1))
        (split (and (get layout 2) (ji-param-exprs-from? params 1)))
        (body-eval (js-uses-ident? body "eval" #t))
        (implicit-args (and own-args (not (ic-has? names "arguments"))))
        (bindings (if implicit-args
                      (list "arguments" #f names) names))
        (plan (ji-hoist-plan body 1 nil #t))
        ; Class constructors are strict and cannot declare var arguments.
        (copies (if split (ji-body-copies names plan 0
                            (and implicit-args (= role "function") (ic-has? plan "arguments")))))
        (slots (ji-var-slots (ji-var-order plan nil) bindings nil)))
    (let ((param-eval (or (and (not split) body-eval) (js-uses-ident? params "eval" #t))))
      (list names (get layout 2) (get layout 3) copies
            (and split body-eval) param-eval (ji-has-use-strict? body 1)
            role (and own-args (ji-needs-arguments? params body (or param-eval body-eval))) slots))))

; Names for Annex B and direct eval, and whether parameters are non-simple.
; Capture names and argument indices at function creation. Each
; invocation gets fresh cells, including when a closure retains a binding.
(define (ji-param-layout params i names complex)
  (if (> i (len params))
      (list names complex (if complex (ji-pattern-layout params 1) (ji-simple-layout names (- (len params) 1) (list))))
      (let ((p (get params i)))
        (let ((pattern (= (kind p) "table")))
          (let ((pat (if (and pattern (= (get p 1) "Rest")) (get p 2) p)))
            (ji-param-layout params (+ i 1) (ji-lex-names-pat pat names #f) (or complex pattern)))))))

; Put the implicit arguments binding inside the parameter boundary so
; var hoisting finds it. Formal parameters are added above it. Arrows
; install only the boundary and inherit arguments through normal lookup.
(define (ji-arguments-env layout ac outer)
  (list "arguments" ac (list JI-PARAMS (get layout 1) outer)))

; Keep the arguments binding in the same place regardless of the call's
; arity. Only materialize the object when syntax can observe it. The scan
; includes closures, default initializers and direct eval in strict code.
(define (ji-needs-arguments? params body has-eval)
  (or has-eval (js-uses-ident? params "arguments" #f) (js-uses-ident? body "arguments" #f)))

; Read from the original frame even when direct eval adds a link
; between the parameters and the fresh body bindings.
(define (ji-param-eval-env has-eval env copies strict)
  (if copies
      (let ((outer (ji-param-eval-env has-eval env (get copies 3) strict))
            (name (get copies 1))
            (source (get (ji-frame-at (get copies 2) env) 2))
            (c (cell (cell-get source) name #t)))
        (list name c outer))
      (if (and has-eval (not strict))
          (let ((evb (es-obj-new))) (list JI-EVARS evb env))
          env)))

(define (ji-make-args args layout is-strict self-box)
  (es-arguments-object args
    (if (or (get layout 2) is-strict) nil (rawget self-box "f"))))

; Keep parameter initialization separate from the body. Its marker is
; visible only while evaluating defaults and destructuring patterns.
(define (ji-pattern-layout params i)
  (if (<= i (len params))
      (list (get params i) (- i 1) (ji-pattern-layout params (+ i 1)))))

; Both plans contain (target argument-index rest). Patterns initialize
; preallocated cells from left to right. Simple plans already contain a
; unique slot per name, ordered like the lexical layout used by addressing.
(define (ji-init-params plan args env layout owner)
  (if (not plan) env
      (let ((p (get plan 1)) (idx (get plan 2)) (rest (get plan 3)))
        (if layout
            (do (if (and (= (kind p) "table") (= (get p 1) "Rest"))
                    (ji-pattern (get p 2) (es-arr-slice-from args idx (es-arg-len args)) env layout nil #f)
                    (ji-pattern p (es-arg args idx) env layout nil #f))
                (ji-init-params rest args env layout owner))
            (let ((outer (ji-init-params rest args env layout owner))
                  (pc (cell (es-arg args idx) p #t)))
              (if (and owner (< idx (es-arg-len args)))
                  (let ((key (es-to-str idx)))
                    (es-arguments-link owner key (fn (v) (cell-set! pc v)))
                    (list p pc outer "mapped" owner key))
                  (list p pc outer)))))))

; Layout names are in reverse source order. Keep only the last index
; for each formal, even if the caller supplies fewer actual arguments.
(define (ji-simple-layout names i seen)
  (if (not names) nil
      (let ((p (get names 1)) (rest (get names 3)))
        (if (get seen p)
            (ji-simple-layout rest (- i 1) seen)
            (list p i (ji-simple-layout rest (- i 1) (assoc seen p #t)))))))

(define (ji-with-global saved-g thunk)
  (let ((cur-g (if ES-R (rawget ES-R "global") nil)))
    (if (or (not saved-g) (rawequal saved-g cur-g))
        (thunk)
        (do (rawset ES-R "global" saved-g)
            (let-values ((ok res) (pcall thunk))
              (rawset ES-R "global" cur-g)
              (if ok res (fail res)))))))

; One activation path for ordinary, async and generator functions.
; The original arguments object is distinct from its mutable binding.
; Constructors already have a binding below the super and home slots.
; Arrows inherit arguments and install only a parameter boundary.
(define (ji-call-params args layout env self-box strict)
  (let ((role (get layout 8))
        (aobj (if (and (= role "function")
                       (or (get layout 9)
                           (and self-box (rawget self-box "legacy"))))
                  (ji-make-args args layout strict self-box)))
        (prefix (if (= role "arrow") (list JI-PARAMS (get layout 1) env) env))
        (outer (ji-param-eval-env (get layout 6) prefix nil strict))
        (base (if (= role "function")
                  (let ((ac (cell aobj "arguments" #t)))
                    (if (and self-box aobj)
                        (let ((fo (rawget self-box "f")))
                          (if (and (es-fn? fo) (rawget fo "[[Legacy]]"))
                              (rawset fo "[[ActiveArguments]]" aobj))))
                    (ji-arguments-env layout ac outer))
                  outer)))
    ; Finish all parameter expressions before exposing body declarations.
    (let ((params (if (get layout 2)
                      (let ((frame (ji-bind-layout (get layout 1) base #f nil)))
                        (ji-init-params (get layout 3) args (list JI-IN-PARAM #t frame)
                                        (list JI-IN-PARAM #f (get layout 1)) nil)
                        (ji-param-eval-env (get layout 5) frame (get layout 4) strict))
                      (ji-init-params (get layout 3) args base nil (if strict nil aobj)))))
      (ji-bind-layout (get layout 10) params "var" nil))))

; Track each name's level from the outside in. A new binding changes
; the height, but no outer name needs renumbering. Both parameters and
; lexical declarations use the same inside-out layout order.
(define (ji-push-level levels name)
  (let ((height (+ (get levels 1) 1)))
    (list height (assoc (get levels 2) name height) (get levels 3) (get levels 4))))

; Mirror the prefix below the parameter slots. Only direct eval can
; insert an unknown number of links. A directive overrides inherited
; sloppy script writes, including in a nested arrow.
(define (ji-function-levels layout outer async generator)
  (if (not (get layout 6))
      (let ((parent (or outer (list 0 (list))))
            (base (if (get layout 7)
                      (ji-push-level (list (get parent 1) (get parent 2)
                                           (if (get parent 3) "strict") #t) JI-STRICT)
                      parent)))
        (if (= (get layout 8) "arrow")
            (ji-push-level base JI-PARAMS)
            (let ((receiver (ji-push-level base JI-THIS))
                  (call (if generator
                            (let ((gen (ji-push-level (ji-push-level receiver JI-GEN) JI-NEW-TARGET)))
                              (if async (ji-push-level gen JI-ASYNC-GEN) gen))
                            (ji-push-level (ji-push-level receiver JI-NEW-TARGET) JI-TCO-OK))))
              (ji-push-level (ji-push-level call JI-PARAMS) "arguments"))))))

(define (ji-lex-levels layout levels)
  (if (not layout) levels
      (ji-push-level (ji-lex-levels (get layout 3) levels) (get layout 1))))

(define (ji-address-private node key levels)
  (let ((level (get (get levels 2) key)))
    (if level (assoc node "private-depth" (- (get levels 1) level)) node)))

(define (ji-binding-depth levels name)
  (let ((level (get (get levels 2) name)))
    (if level (- (get levels 1) level))))

; Mirror the lexical frames installed by evaluation. A chain adds a
; short-circuit target. Functions and classes address their own bodies.
(define (ji-address-function node levels)
  (let ((base (list (get node 1) (get node 2) (get node 3) (get node 4) (get node 5) (get node 6))))
    (let ((full (if (> (len node) 6)
                    (let ((n7 (assoc base 7 (get node 7))))
                      (if (> (len node) 7) (assoc n7 8 (get node 8)) n7))
                    base)))
      (assoc full "outer" levels))))

(define (ji-home-property? kind)
  (or (= kind "method") (= kind "get") (= kind "set")))

(define (ji-address-expr e levels)
  (if (not e) e
      (let ((tag (get e 1)) (a (get e 2)))
        (cond ((= tag "Ident")
               (let ((depth (ji-binding-depth levels a))
                     (node (if (> (len e) 2) (list tag a (get e 3)) (list tag a))))
                 (cond (depth (assoc node "depth" depth))
                       ((get levels 3) (assoc node "global" (get levels 3)))
                       (else e))))
              ((= tag "PrivStr") (ji-address-private (list tag a) a levels))
              ((and (= tag "This") (get (get levels 2) JI-THIS))
               (list "CellSlot" (- (get levels 1) (get (get levels 2) JI-THIS))))
              ((and (= tag "Meta") (= a "new.target") (get (get levels 2) JI-NEW-TARGET))
               (list "CellSlot" (- (get levels 1) (get (get levels 2) JI-NEW-TARGET))))
              ; Named expressions install a separate self binding.
              ((and (= tag "FuncExpr") (not a)) (ji-address-function e levels))
              ; Carry only the lexical layout across an arrow boundary.
              ; Its own activation decides how far to shift outer slots.
              ((= tag "Arrow")
               (let ((base (list tag a (get e 3) (get e 4) (get e 5))))
                 (let ((full (if (> (len e) 5) (assoc base 6 (get e 6)) base)))
                   (assoc full "outer" levels))))
              ((= tag "WebCompatCallTarget")
               (list tag (ji-address-expr a levels)))
              ((or (= tag "BinaryChain") (= tag "BinSteps"))
               (list tag (ji-address-expr a levels) (ji-address-expr (get e 3) levels)))
              ((or (= tag "Binary") (= tag "Logical") (= tag "Assign"))
               (list tag a (ji-address-expr (get e 3) levels) (ji-address-expr (get e 4) levels)))
              ((or (= tag "Seq") (= tag "Array") (= tag "Template") (= tag "Object"))
               (list tag (ji-address-exprs a 1 levels (list))))
              ((or (= tag "Spread") (= tag "SpreadProp"))
               (list tag (ji-address-expr a levels)))
              ((= tag "Yield") (list tag (ji-address-expr a levels) (get e 3)))
              ((= tag "Prop")
               (list tag (if (= (get e 4) 1) (ji-address-expr a levels) a)
                     (ji-address-expr (get e 3)
                       (if (ji-home-property? (get e 5)) (ji-push-level levels JI-HOME) levels))
                     (get e 4) (get e 5)))
              ((= tag "Chain")
               (list tag (ji-address-expr a (ji-push-level levels JI-CHAIN-BRK))))
              ((= tag "Cond")
               (list tag (ji-address-expr a levels) (ji-address-expr (get e 3) levels) (ji-address-expr (get e 4) levels)))
              ((or (= tag "Unary") (= tag "BinStep")) (list tag a (ji-address-expr (get e 3) levels)))
              ((= tag "Update") (list tag a (get e 3) (ji-address-expr (get e 4) levels)))
              ((= tag "Member")
               (let ((member (list tag (ji-address-expr a levels)
                                   (if (= (get e 4) 1) (ji-address-expr (get e 3) levels) (get e 3))
                                   (get e 4) (get e 5))))
                 (if (ji-priv-key? (get e 4))
                     (ji-address-private member (get e 3) levels)
                     (let ((strict (ji-known-strict levels)))
                       (if (= strict nil) member (assoc member "strict" strict))))))
              ((or (= tag "Call") (= tag "New"))
               (list tag (ji-address-expr a levels) (ji-address-exprs (get e 3) 1 levels (list)) (get e 4)))
              (else e)))))

(define (ji-address-exprs args i levels out)
  (if (> i (len args)) out
      (ji-address-exprs args (+ i 1) levels (assoc out i (ji-address-expr (get args i) levels)))))

; Only fresh names add slots. Both addressing and execution use this
; inside-out order, including when all declarations reuse parameters.
(define (ji-var-slots plan locals slots)
  (if (not plan) slots
      (let ((name (get plan 1)))
        (if (or (ic-has? locals name) (ic-has? slots name))
            (ji-var-slots (get plan 3) locals slots)
            (ji-var-slots (get plan 3) locals (list name #f slots))))))

; Dynamic scope or unsupported statements cancel the entire address pass.
; Keep the same declaration plan even when references need runtime lookup.
(define (ji-address-body body expr layout outer)
  (let ((dynamic (or (get layout 5) (and (get layout 10) (get layout 6))))
        (code (if dynamic body
                  (let ((base (or outer (list 0 (list))))
                        (levels (if (get layout 2)
                                    (ji-lex-levels (get layout 4) (ji-lex-levels (get layout 1) base))
                                    (ji-lex-levels (get layout 3) base))))
                    (if expr (ji-address-expr body levels)
                        (or (ji-address-scope body (ji-lex-levels (get layout 10) levels) #f) body)))))
        ; Parameter conflicts are lexical even if direct eval disables
        ; addressing. Class constructors and static blocks are strict.
        (candidates (if (not (or expr (get layout 7) (ji-known-strict outer)))
                        (ji-b33-enter body nil (get layout 1) #t #f))))
    ; Raw source blocks have only numbered slots. If addressing was
    ; skipped, copy their statements before attaching named metadata.
    (if candidates
        (assoc (if (= code body) (ji-address-stmts body 1 nil (list) #f) code) "annex-b" candidates)
        code)))

(define (ji-address-scope body levels block)
  (let ((layout (ji-lex-names-stmts body 1 nil block))
        (base (if (and block layout) (ji-push-level levels JI-BLOCK) levels)))
    (ji-address-stmts body 1 (ji-lex-levels layout base) (list) (not block))))

; Only declarations instantiated by the hoist pass capture this exact
; scope. Block functions still use the lexical and Annex B plans.
(define (ji-address-stmts body i levels out hoisted)
  (if (> i (len body)) out
      (let ((node (get body i))
            (decl (and hoisted (= (get node 1) "FuncDecl")))
            (s (if (or decl (not levels)) node (ji-address-stmt node levels))))
        (if s (ji-address-stmts body (+ i 1) levels
                (assoc (if (and decl (not (get out "hoist-levels")))
                           (assoc out "hoist-levels" levels) out) i s) hoisted)))))

(define (ji-address-cases cases i levels out)
  (if (> i (len cases)) out
      (let ((clause (get cases i))
            (body (ji-address-stmts (get clause 3) 1 levels (list) #f)))
        (if body
            (ji-address-cases cases (+ i 1) levels
              (assoc out i (list "Case" (ji-address-expr (get clause 2) levels) body)))))))

(define (ji-address-decls decls i levels out)
  (if (> i (len decls)) out
      (let ((d (get decls i)) (name (get d 2))
            (level (and (= (kind name) "string") (get (get levels 2) name)))
            (node (list (get d 1) name (ji-address-expr (get d 3) levels))))
        (ji-address-decls decls (+ i 1) levels
          (assoc out i (if level (assoc node "depth" (- (get levels 1) level)) node))))))

(define (ji-address-stmt s levels)
  (let ((tag (get s 1)) (a (get s 2)))
    (cond ((or (= tag "Return") (= tag "ExprStmt") (= tag "Throw"))
           (let ((node (list tag (ji-address-expr a levels)))
                 (strict (if (= tag "Return") (ji-known-strict levels))))
             (if (= strict nil) node (assoc node "strict" strict))))
          ((or (= tag "Empty") (= tag "Break") (= tag "Continue")) s)
          ((and (= tag "VarDecl") (or (= a "var") (= a "let") (= a "const")))
           (list tag a (ji-address-decls (get s 3) 1 levels (list))))
          ((= tag "Block")
           (let ((body (ji-address-scope a levels #t)))
             (if body (list tag body))))
          ((= tag "Switch")
           ; The discriminant runs outside the shared case environment.
           ; Even the first case test can see later declarations in their TDZ.
           (let ((cases (get s 3)) (layout (ji-hoist-cases-lex cases 1 nil #t))
                 (inner (if layout (ji-lex-levels layout (ji-push-level levels JI-BLOCK)) levels))
                 (clauses (ji-address-cases cases 1 inner (list))))
             (if clauses
                 (let ((node (list tag (ji-address-expr a levels) clauses)))
                   (if layout (assoc node "layout" layout) node)))))
          ((= tag "Try")
           ; Each arm owns a block. Only the handler sees the parameter.
           ; Keep absent arms distinct from unsupported statements.
           (let ((layout (ji-catch-layout s))
                 (tlevels (ji-push-level levels JI-TCO-OK))
                 (body (ji-address-scope a tlevels #t))
                 (catch-base (if (get s 5) tlevels levels))
                 (handler (if (get s 4) (ji-address-scope (get s 4) (ji-lex-levels layout catch-base) #t)))
                 (finish (if (get s 5) (ji-address-scope (get s 5) levels #t))))
             (if (and body (or (not (get s 4)) handler) (or (not (get s 5)) finish))
                 (let ((node (list tag body (get s 3) handler finish)))
                   (if layout (assoc node "layout" layout) node)))))
          ((or (= tag "While") (= tag "DoWhile"))
           (let ((post (= tag "DoWhile"))
                 (body (ji-address-stmt (if post a (get s 3)) levels)))
             (if body
                 (if post (list tag body (ji-address-expr (get s 3) levels))
                     (list tag (ji-address-expr a levels) body)))))
          ((= tag "If")
           (let ((yes (ji-address-stmt (get s 3) levels))
                 (no (if (get s 4) (ji-address-stmt (get s 4) levels))))
             (if (and yes (or (not (get s 4)) no))
                 (list tag (ji-address-expr a levels) yes no))))
          ((and (or (= tag "ForIn") (= tag "ForOf")) (= (get a 1) "VarDecl")
                (or (= (get a 2) "let") (= (get a 2) "const")))
           ; The loop names already shadow outer names while evaluating
           ; the RHS, before the first iteration initializes any binding.
           (let ((left (ji-loop-head a)) (inner (ji-lex-levels (get left "layout") levels))
                 (body (ji-address-stmt (get s 4) inner)))
             (if body
                 (let ((right (ji-address-expr (get s 3) inner)))
                   (if (= tag "ForOf") (list tag left right body (get s 5))
                       (list tag left right body))))))
          ((= tag "For")
           ; Cloning the loop head changes cell identity, never its layout.
           (let ((decl (and a (= (get a 1) "VarDecl")))
                 (layout (ji-for-layout a))
                 (inner (ji-lex-levels layout levels))
                 (init (if decl (ji-address-stmt a inner) (ji-address-expr a levels)))
                 (body (ji-address-stmt (get s 5) inner)))
             (if (and body (or (not a) init))
                 (let ((loop (list tag init (ji-address-expr (get s 3) inner) (ji-address-expr (get s 4) inner) body)))
                   (if layout (assoc loop "layout" layout) loop))))))))

; Divide the fixed path for the same reason as ji-bind-layout. Each
; half returns one frame, releasing its temporaries before the next.
(define (ji-frame-at depth env)
  (cond ((= depth 0) env)
        ((= depth 1) (get env 3))
        (else (let ((half (// depth 2)))
                (ji-frame-at (- depth half) (ji-frame-at half env))))))

(define (ji-ident-write-ref e env)
  (let ((depth (get e "depth")) (name (get e 2)))
    (cond (depth (ji-frame-at depth env))
          ((get e "global")
           (if (= (get e "global") "strict") (ji-write-ref JI-STRICT name)))
          (else (ji-resolve-write env name)))))

; Addressed cells bypass this search. Script globals stay live and use
; the same unbound-read semantics in strict and sloppy scripts.
(define (ji-ident-binding e env)
  (if (not (get e "global")) (ji-resolve-binding env (get e 2))))

(define (ji-async-result run)
  (let-values ((ok res) (pcall run))
    (if ok (es-promise-resolve res) (es-promise-reject (es-normalize-err res)))))

; All function kinds share the same local layout and address pass.
(define (ji-make-func node env outer)
  (let ((name (get node 2)) (params (get node 3)) (body (get node 4))
        (generator (= (get node 5) 1)) (async (= (get node 6) 1))
        (src (if (= (get node 1) "FuncDecl") (get node 8) (get node 7)))
        (method (if (= (get node 1) "FuncDecl") nil (get node 8)))
        (layout (ji-activation-layout params body "function"))
        (levels (ji-function-levels layout outer async generator))
        (code (ji-address-body body #f layout levels))
        (legacy (and (not generator) (not async) (not (= method 1))
                     (not (ji-fn-strict? layout env outer)))))
    (let ((f (if generator (ji-make-gen-fn name params code env async layout outer)
        (let ((is-strict (ji-fn-strict? layout env outer))
              (fenv (ji-fn-env layout env))
              (self-box (if (or (not async) (get layout 9)) (table)))
              (saved-g (if (and (not async) ES-R) (rawget ES-R "global"))))
          (if (and legacy self-box) (rawset self-box "legacy" #t))
          (let ((f (ji-fn-finish
                     (fn (raw-this args new-target)
                       (let ((run (fn ()
                                    (let ((tc (cell (ji-eff-this is-strict raw-this) JI-THIS #t))
                                          (receiver (list JI-THIS tc fenv))
                                          (nc (cell new-target JI-NEW-TARGET #t))
                                          (call (list JI-NEW-TARGET nc receiver))
                                          (base (list JI-TCO-OK (if (and is-strict (not async)) "y" "n") call)))
                                      (ic-body code (ji-call-params args layout base self-box is-strict))))))
                         (if async
                             (ji-async-result run)
                             (if legacy
                                 (let ((fo (rawget self-box "f"))
                                       (prev (rawget (rawget self-box "f") "[[ActiveArguments]]")))
                                   (let-values ((ok res) (pcall (fn ()
                                     (ji-with-global saved-g (fn () (ji-with-frame fo run))))))
                                     (rawset fo "[[ActiveArguments]]" (if (es-nil? prev) ES-NULL prev))
                                     (if ok res (fail res))))
                                 (ji-with-global saved-g (fn () (ji-with-frame (rawget self-box "f") run)))))))
                     name params is-strict async)))
            (if self-box (rawset self-box "f" f))
            (if async (ji-set-fn-proto f "AsyncFunction.prototype") f))))))
      (if (es-str? src) (rawset f "[[SourceText]]" src))
      (if legacy
          (do (rawset f "[[Legacy]]" #t)
              (rawset f "[[ActiveArguments]]" ES-NULL)))
      f)))

(define (ji-gen-wrap-res is-async v done)
  (let ((res (es-obj-new)))
    (rawset res "value" v)
    (rawset res "done" done)
    (if is-async (es-promise-resolve res) res)))

(define (ji-gen-yield-info s)
  (let ((tag (get s 1)))
    (cond ((and (= tag "ExprStmt") (= (get (get s 2) 1) "Yield"))
           (list (get s 2) nil))
          ((and (= tag "Return") (get s 2) (= (get (get s 2) 1) "Yield") (= (get (get s 2) 3) 1))
           (list (get s 2) nil #t))
          ((and (= tag "VarDecl") (= (len (get s 3)) 1))
           (let ((d (get (get s 3) 1)))
             (if (and (= (kind (get d 2)) "string") (get d 3) (= (get (get d 3) 1) "Yield"))
                 (list (get d 3) (get d 2))
                 nil)))
          ((and (= tag "ExprStmt") (= (get (get s 2) 1) "Assign") (= (get (get s 2) 2) "="))
           (let ((ae (get s 2)))
             (if (and (= (get (get ae 3) 1) "Ident") (= (get (get ae 4) 1) "Yield"))
                 (list (get ae 4) (get (get ae 3) 2))
                 nil)))
          (else nil))))

; The step planner and resume path must agree on the same statement list.
(define (ji-gen-loop-stmts body)
  (if (= (get body 1) "Block") (get body 2) (list body)))

; Scan each subtree once. nil means unsupported, #f means supported
; without a yield, and #t means supported with at least one yield.
; An unsupported child invalidates the plan even after an earlier yield.
(define (ji-gen-scan stmts i found)
  (cond ((= found nil) nil)
        ((or (not stmts) (> i (len stmts))) found)
        (else (ji-gen-scan stmts (+ i 1) (ji-gen-scan-stmt (get stmts i) found)))))

(define (ji-gen-scan-stmt s found)
  (let ((tag (get s 1)))
    (cond ((or (= tag "ExprStmt") (= tag "Return") (ji-runtime-declaration? tag))
           (or found (ji-ast-any? s #t)))
          ((or (= tag "FuncDecl") (= tag "Throw") (= tag "Empty")) found)
          ((= tag "Try")
           (let ((body (ji-gen-scan (get s 2) 1 found))
                 (caught (ji-gen-scan (get s 4) 1 body)))
             (ji-gen-scan (get s 5) 1 caught)))
          ; The ordinary loop handles its own breaks and continues.
          ; It can run as a single step only if neither suspension nor
          ; a return from the surrounding generator can cross that step.
          ((and (= tag "For") (not (ji-ast-any? s #t)) (not (ji-stmt-transfer? s #f))) found)
          ((= tag "ForOf")
           (or (ji-gen-scan (ji-gen-loop-stmts (get s 4)) 1 (ji-ast-any? (get s 2) #t)) nil))
          ((and (= tag "While") (= (get (get s 3) 1) "Block")
                (not (ji-ast-any? (get s 2) #t)))
           (or (ji-gen-scan (get (get s 3) 2) 1 #f) nil))
          (else nil))))

; Generator roots use ordinary function hoisting. Nested blocks install
; their own lexical bindings before creating resumable closures.
; Resumption selects a closure by program counter. The closure retains its statement
; and source position, so reading the counter never turns syntax into run-time data.
; Enter a fresh scope for each block or loop iteration. A using head
; registers before the body so it is released last. Keep ownership on
; the frame through suspension, including a suspended finally.
(define (ji-gen-plan stmts outer owner left val)
  (let ((using (or (and left (ji-using-decl? left)) (ji-has-using? stmts 1)))
        (items (if using (es-arr-new)))
        (dc (cell items JI-DISPOSE #t))
        (base (if using (list JI-DISPOSE dc outer) outer))
        (scope (if left (ji-loop-var-env left base) base)))
    (if using (rawset owner "dispose" items))
    (if left (ji-init-loop-var left val scope))
    (let ((layout (ji-lex-names-stmts stmts 1 nil #t)) (env (ji-enter-lex layout scope #t)))
      (ji-init-block-fns layout 0 env)
      (ji-gen-plan-from stmts 1 1 env layout (table) 1))))

; A suspended declarator must not reinitialize earlier bindings. Give
; each declarator its own step, keeping the enclosing scope and TDZ intact.
(define (ji-gen-plan-from stmts i j env layout steps pc)
  (if (> i (len stmts)) steps
      (let ((node (get stmts i))
            (decls (if (= (get node 1) "VarDecl") (get node 3)))
            (split (and decls (> (len decls) 1)))
            (more (and split (< j (len decls))))
            (s (if split (list "VarDecl" (get node 2) (list (get decls j))) node))
            (yi (ji-gen-yield-info s))
            (replay (ji-gen-replay-node s yi)))
        (js-tick)
        (rawset steps pc
          (fn (st body is-async cur owner) (ji-gen-stmt s pc st body is-async cur owner env layout yi replay)))
        (ji-gen-plan-from stmts (if more i (+ i 1)) (if more (+ j 1) 1)
                          env layout steps (+ pc 1)))))

; A declaration initializes its preallocated cell. Assignment still checks
; the temporal dead zone and immutability when the generator resumes.
(define (ji-gen-setter s name env layout)
  (if name
      (if (and (= (get s 1) "VarDecl") (not (= (get s 2) "var")))
          (fn (value)
            (ji-register-resource (get s 2) value env)
            (ji-pattern name value env layout nil #f))
          (fn (value) (ji-assign-name name value env)))
      nil))

(define (ji-gen-assign st value)
  (let ((setter (rawget st "assign")))
    (if setter (do (rawset st "assign" nil) (setter value)))))

; Both kinds of resume frame keep the parent steps and a catch binder. No catch
; pattern is recovered from a mutable frame when an exception arrives.
(define (ji-gen-try-frame owner s steps pc env)
  (let ((tf (table)) (fin (get s 5)) (protected (ji-protected-env env)))
    (rawset tf "prev" (rawget owner "tstack"))
    (rawset tf "bstmts" steps)
    (rawset tf "bpc" (+ pc 1))
    (rawset tf "phase" "try")
    (if (get s 4)
        (rawset tf "cb"
          (fn (err) (ji-gen-plan (get s 4) (ji-catch-env s (if fin protected env) err) tf nil nil))))
    (if fin (rawset tf "fb" (fn () (ji-gen-plan fin env tf nil nil))))
    (rawset owner "tstack" tf)
    (rawset owner "body" (ji-gen-plan (get s 2) protected tf nil nil))))

(define (ji-gen-step-del st body is-async ga)
  (let ((rec (rawget st "del")))
    (let ((it (rawget rec "it"))
          (next-fn (rawget rec "next"))
          (arg-a (es-args-1 (es-arg ga 0))))
      (let ((raw-r (es-fn-call next-fn it arg-a)))
        (let ((r (if is-async (ji-await-val raw-r) raw-r)))
          (if (not (es-object-or-fn? r))
              (es-throw-type-error "Iterator result is not an object")
              (if (es-to-bool (es-obj-get r "done"))
                  (let ((dv (es-obj-get r "value")))
                    (ji-gen-assign st dv)
                    (rawset st "del" nil)
                    (if (rawget st "del-ret")
                        (ji-gen-return st body is-async dv)
                        nil))
                  (if is-async (ji-gen-wrap-res #t (es-obj-get r "value") #f) r))))))))

; Replay visits completed operands and resume values in evaluation order.
; Only wrap value positions. References, including assignment targets and
; method receivers, must keep their original syntax.
(define (ji-gen-replay-value e)
  (if e
      (let ((tag (get e 1)) (a (get e 2)))
        (cond ((or (= tag "PrivStr") (= tag "Hole")) e)
              ; Materialize the spread before suspension. The source may
              ; mutate and an iterator must not be consumed a second time.
              ((= tag "Spread")
               (if (ji-ast-any? a #t)
                   (list tag (ji-gen-replay-value a))
                   (list tag (list "GenSaved" (list "Array" (list e))))))
              ((= tag "Yield") (list tag (ji-gen-replay-value a) (get e 3)))
              ((or (= tag "BinaryChain") (= tag "BinSteps"))
               (list tag (ji-gen-replay-value a) (ji-gen-replay-value (get e 3))))
              ((= tag "BinStep") (list tag a (ji-gen-replay-value (get e 3))))
              ((or (= tag "Binary") (= tag "Logical"))
               (list tag a (ji-gen-replay-value (get e 3)) (ji-gen-replay-value (get e 4))))
              ((= tag "Cond")
               (list tag (ji-gen-replay-value a) (ji-gen-replay-value (get e 3)) (ji-gen-replay-value (get e 4))))
              ((or (= tag "Seq") (= tag "Array")) (list tag (ji-gen-replay-values a 1 (list))))
              ((ji-ast-any? e #t) e)
              (else (list "GenSaved" e))))))

(define (ji-gen-replay-values exprs i out)
  (if (> i (len exprs)) out
      (ji-gen-replay-values exprs (+ i 1) (assoc out i (ji-gen-replay-value (get exprs i))))))

(define (ji-gen-replay-declaration s)
  (if (= (get s 1) "VarDecl")
      (let ((d (get (get s 3) 1)) (init (get d 3)))
        (if init
            (list "VarDecl" (get s 2) (list (list "Declarator" (get d 2) (ji-gen-replay-value init))))
            s))
      s))

; Only syntax determines whether a step needs replay. Prepare its
; operands once, alongside the program counter and the direct yield plan.
(define (ji-gen-replay-node s yi)
  (let ((tag (get s 1)) (value (get s 2)))
    (cond (yi
           (let ((ye (get yi 1)))
             (if (and (not (= (get ye 3) 1)) (ji-ast-any? (get ye 2) #t))
                 (ji-gen-replay-value ye))))
          ((or (= tag "ExprStmt") (= tag "Return"))
           (if (and value (ji-ast-any? value #t)) (ji-gen-replay-value value)))
          ((and (ji-runtime-declaration? tag) (ji-ast-any? s #t))
           (ji-gen-replay-declaration s)))))

; The generator cell identifies the nearest activation, even for an
; eager generator created inside an expression that suspends.
(define (ji-gen-cursor gc)
  (if gc (rawget (cell-get gc) "cursor")))

; A replay cursor belongs to one resume. Its completed values belong to
; this suspension and survive until completion or abrupt unwinding.
(define (ji-gen-replay st run)
  (let ((rep (table)))
    (rawset rep "vals" (or (rawget st "yvals") (es-arr-new)))
    (rawset rep "i" 0)
    (rawset st "cursor" rep)
    (with-break (fn (yk)
      (rawset rep "k" yk)
      (run rep)))
    (rawset st "cursor" nil)
    (let ((paused (rawget rep "y")))
      (rawset st "yvals" (if paused (rawget rep "vals")))
      (rawset st "yclose" (if paused (rawget rep "yclose"))))
    rep))

(define (ji-gen-step-replay st body is-async node setter env pc is-ret layout)
  (let ((rep (ji-gen-replay st (fn (cursor)
               (if (ji-runtime-declaration? (get node 1))
                   (ji-init-declaration node env #f layout)
                   (let ((value (ji-expr node env)))
                     (if is-ret (rawset cursor "rv" value) (if setter (setter value)))))))))
    (rawset st "assign" nil)
    (if (rawget rep "y")
        (do (rawset (or (rawget st "forof") st) "pc" pc)
            (ji-gen-wrap-res is-async (rawget rep "v") #f))
        (if is-ret
            (ji-gen-return st body is-async (rawget rep "rv"))
            (ji-gen-resume st body is-async)))))

(define (ji-gen-step-forof st body is-async)
  (let ((fo (rawget st "forof")))
    (js-tick)
    (let ((rec (rawget fo "rec")) (bstmts (rawget fo "body")) (bpc (rawget fo "pc")))
      (if (= bpc 0)
          (let ((has-lval (rawget fo "has-lval")))
            (let ((val (if has-lval (rawget fo "lval") (if (rawget fo "is-fa") (ji-async-iter-step rec) (ji-iter-step rec #t)))))
              (if (and (not has-lval) (rawget rec "done"))
                  (do (rawset st "forof" (rawget fo "outer")) (ji-gen-resume st body is-async))
                  (let ((bind (rawget fo "bind")))
                    (if (rawget fo "replay")
                        (let ((rep (ji-gen-replay st (fn (cursor) (rawset fo "body" (bind val))))))
                          (if (rawget rep "y")
                              (do (rawset fo "has-lval" #t) (rawset fo "lval" val)
                                  (ji-gen-wrap-res is-async (rawget rep "v") #f))
                              (do (rawset fo "has-lval" #f) (rawset fo "lval" nil)
                                  (rawset fo "pc" 1)
                                  (ji-gen-step-forof st body is-async))))
                        (do (rawset fo "body" (bind val))
                          (rawset fo "pc" 1)
                          (ji-gen-step-forof st body is-async)))))))
          (if (> bpc (len bstmts))
              (ji-gen-end-block st body is-async fo)
              ((get bstmts bpc) st body is-async bstmts fo))))))

; Detach before invoking user code. If disposal fails, unwinding
; revisits this frame to close the iterator without disposing twice.
(define (ji-gen-dispose owner is-err err)
  (let ((items (rawget owner "dispose")))
    (if items
        (do (rawset owner "dispose" nil)
            (ji-dispose-scope items is-err err)))))

(define (ji-gen-finish st is-err err)
  (rawset st "done" #t)
  (ji-gen-dispose st is-err err))

(define (ji-gen-step-loop st body is-async)
  (if (rawget st "done")
      (ji-gen-wrap-res is-async ES-UNDEF #t)
      (let ((pc (rawget st "pc")) (cur (let ((b (rawget st "body"))) (if b b body))))
        (if (> pc (len cur))
            (ji-gen-end-block st body is-async nil)
            ((get cur pc) st body is-async cur st)))))

; Loop iterations and the enclosing generator share the same frame protocol.
; A finally can suspend. Its pending completion belongs to the frame, so a
; second return or throw in that finally supersedes the saved completion.
(define (ji-gen-resume st body is-async)
  (if (rawget st "forof") (ji-gen-step-forof st body is-async) (ji-gen-step-loop st body is-async)))

(define (ji-gen-enter st body is-async owner steps)
  (rawset owner "body" steps)
  (rawset owner "pc" 1)
  (ji-gen-resume st body is-async))

(define (ji-gen-end-block st body is-async fo)
  (let ((owner (if fo fo st)))
    (let ((tf (rawget owner "tstack")))
      (if tf (ji-gen-dispose tf #f nil))
      (if tf
          (if (and (not (= (rawget tf "phase") "fin")) (rawget tf "fb"))
              (do (rawset tf "phase" "fin")
                  (ji-gen-enter st body is-async owner ((rawget tf "fb"))))
              (do (rawset owner "tstack" (rawget tf "prev"))
                  (if (rawget tf "pending")
                      (ji-gen-abrupt st body is-async (rawget tf "pending") (rawget tf "value"))
                      (do (rawset owner "body" (rawget tf "bstmts"))
                          (rawset owner "pc" (rawget tf "bpc"))
                          (ji-gen-resume st body is-async)))))
          (if fo
              (do (ji-gen-dispose fo #f nil)
                  (rawset fo "pc" 0)
                  (ji-gen-step-forof st body is-async))
              (do (ji-gen-finish st #f nil) (ji-gen-wrap-res is-async ES-UNDEF #t)))))))

(define (ji-gen-abrupt st body is-async op value)
  (js-tick)
  (let ((fo (rawget st "forof")))
    (let ((owner (if fo fo st)))
      (let ((tf (rawget owner "tstack")))
        (cond (tf
               (ji-gen-dispose tf (= op "throw") value)
               (let ((phase (rawget tf "phase")) (cb (rawget tf "cb")) (fb (rawget tf "fb")))
                 (cond ((and (= op "throw") (= phase "try") cb)
                        (rawset tf "phase" "catch")
                        (ji-gen-enter st body is-async owner (cb value)))
                       ((and (not (= phase "fin")) fb)
                        (rawset tf "phase" "fin")
                        (rawset tf "pending" op) (rawset tf "value" value)
                        (ji-gen-enter st body is-async owner (fb)))
                       (else
                        (rawset owner "tstack" (rawget tf "prev"))
                        (ji-gen-abrupt st body is-async op value)))))
              (fo
               (ji-gen-dispose fo (= op "throw") value)
               ; IteratorClose preserves a pending throw, but can replace a return.
               (rawset st "forof" (rawget fo "outer"))
               (let ((rec (rawget fo "rec")) (async-loop (rawget fo "is-fa")))
                 (if (= op "throw")
                     (pcall (fn () (ji-iter-close rec async-loop)))
                     (ji-iter-close rec async-loop)))
               (ji-gen-abrupt st body is-async op value))
              ((= op "throw") (fail value))
              (else (ji-gen-finish st #f nil) (ji-gen-wrap-res is-async value #t)))))))

(define (ji-gen-stmt s pc st body is-async cur owner env layout yi replay)
  (let ((tag (get s 1)))
    (js-tick)
    (rawset owner "pc" (+ pc 1))
    (cond ((= tag "Try")
           (ji-gen-try-frame owner s cur pc env)
           (rawset owner "pc" 1)
           (ji-gen-resume st body is-async))
          (replay
           (ji-gen-step-replay st body is-async replay
             (if yi (ji-gen-setter s (get yi 2) env layout)) env pc (= tag "Return") layout))
          (yi
           (let ((ye (get yi 1)))
             (rawset st "assign" (ji-gen-setter s (get yi 2) env layout))
             (let ((raw-v (if (get ye 2) (ji-expr (get ye 2) env) ES-UNDEF)))
               (if (= (get ye 3) 1)
                   (let ((rec (ji-iter-open raw-v is-async)))
                     (rawset st "del" rec)
                     (rawset st "del-ret" (get yi 3))
                     (let ((dr (ji-gen-step-del st body is-async (es-args-1 ES-UNDEF))))
                       (if dr dr (ji-gen-resume st body is-async))))
                   (ji-gen-wrap-res is-async (if is-async (ji-await-val raw-v) raw-v) #f)))))
          ((= tag "Return")
           (ji-gen-return st body is-async (if (get s 2) (ji-expr (get s 2) env) ES-UNDEF)))
          ((ji-runtime-declaration? tag)
           (ji-init-declaration s env #f layout)
           (ji-gen-resume st body is-async))
          ((= tag "ForOf")
           (let ((is-fa (= (get s 5) 1)) (left (ji-loop-head (get s 2))))
             (let ((rec (ji-iter-open (ji-expr (get s 3) (ji-loop-var-env left env)) is-fa))
                   (fo (table)))
               (rawset fo "rec" rec) (rawset fo "is-fa" is-fa)
               (rawset fo "replay" (ji-ast-any? left #t))
               (rawset fo "bind"
                 (fn (val) (ji-gen-plan (ji-gen-loop-stmts (get s 4)) env fo left val)))
               (rawset fo "pc" 0)
               (rawset fo "outer" (rawget st "forof"))
               (rawset st "forof" fo)
               (ji-gen-step-forof st body is-async))))
          ((= tag "While")
           (if (es-to-bool (ji-expr (get s 2) env))
               (let ((tf (table)))
                 (rawset tf "prev" (rawget owner "tstack"))
                 (rawset tf "bstmts" cur) (rawset tf "bpc" pc)
                 (rawset tf "phase" "fin")
                 (rawset owner "tstack" tf)
                 (rawset owner "body" (ji-gen-plan (get (get s 3) 2) env tf nil nil))
                 (rawset owner "pc" 1)))
           (ji-gen-resume st body is-async))
          ((or (= tag "FuncDecl") (= tag "Empty"))
           (ji-gen-resume st body is-async))
          (else
           (with-return (fn (ret) (ji-stmt s env ret nil nil nil)))
           (ji-gen-resume st body is-async)))))

(define (ji-gen-clear-yield st)
  (rawset st "cursor" nil)
  (rawset st "del" nil) (rawset st "del-ret" nil)
  (rawset st "assign" nil) (rawset st "yvals" nil)
  (rawset st "yclose" nil))

(define (ji-gen-drain st body)
  (let ((q (rawget st "queue")) (qh (rawget st "qhead")))
    (if (and (es-tbl? q) (< qh (es-arr-len q)))
        (let ((req (es-arg q qh)))
          (rawset st "qhead" (+ qh 1))
          (es-enqueue-job (fn ()
            (let ((r (ji-gen-run st body #t (get req 1))) (cap (get req 2)))
              (if (and (es-tbl? r) (= (rawget r "[[PromiseState]]") "rejected"))
                  (es-prom-cap-call cap "reject" (rawget r "[[PromiseResult]]"))
                  (if (and (es-tbl? r) (= (rawget r "[[PromiseState]]") "fulfilled"))
                      (es-prom-cap-call cap "resolve" (rawget r "[[PromiseResult]]"))
                      (let ((th (es-obj-get r "then")))
                        (if (es-fn? th)
                            (es-fn-call th r (es-args-2 (rawget cap "resolve") (rawget cap "reject")))
                            (es-prom-cap-call cap "resolve" r))))))))))))

(define (ji-gen-run st body is-async run)
  (if (rawget st "executing")
      (if is-async
          (let ((cap (es-prom-new-cap (rawget ES-R "Promise"))))
            (if (not (es-tbl? (rawget st "queue")))
                (do (rawset st "queue" (es-arr-new))
                    (rawset st "qhead" 0)))
            (es-arr-push (rawget st "queue") (list run cap))
            (rawget cap "promise"))
          (es-throw-type-error "Generator is already running"))
      (do (rawset st "executing" #t)
          (let-values ((ok res) (pcall run))
            (ji-gen-settle st body is-async ok res)))))

; User code in a disposer or iterator close can throw or try to resume
; the generator. Keep it executing until unwinding reaches a suspension
; or completion. Drain the async queue only once per request.
(define (ji-gen-settle st body is-async ok res)
  (if (not ok) (ji-gen-clear-yield st))
  (if (and (not ok) (or (rawget st "forof") (rawget st "tstack") (rawget st "dispose")))
      (let-values ((handled value) (pcall (fn ()
        (if (or (rawget st "forof") (rawget st "tstack"))
            (ji-gen-abrupt st body is-async "throw" res)
            (ji-gen-finish st #t res)))))
        (ji-gen-settle st body is-async handled value))
      (do (if (not ok) (rawset st "done" #t))
          (rawset st "executing" #f)
          (let ((out (if ok res (if is-async (es-promise-reject (es-normalize-err res)) (fail res)))))
            (if is-async (ji-gen-drain st body))
            out))))

(define (ji-gen-return st body is-async value)
  (ji-gen-clear-yield st)
  (let ((rv (if is-async
                (let ((pr (es-global-get "Promise")))
                  (ji-await-val (es-fn-call (es-obj-get pr "resolve") pr (es-args-1 value))))
                value)))
    (ji-gen-abrupt st body is-async "return" rv)))

; Forward abrupt resumes to yield* before unwinding the enclosing frames.
(define (ji-gen-forward st body is-async method value)
  (let ((del (rawget st "del")))
    (if (not del)
        (do (let ((yc (rawget st "yclose")))
              (if yc (if (= method "return") (ji-iter-close yc #f) (ji-iter-close-quiet yc))))
            (if (= method "return")
                (ji-gen-return st body is-async value)
                (fail (es-err-wrap value))))
        (let ((it (rawget del "it")) (mfn (es-obj-get (rawget del "it") method)))
          (if (es-nullish? mfn)
              (if (= method "return")
                  (ji-gen-return st body is-async value)
                  (do (ji-iter-close del is-async)
                      (es-throw-type-error "The iterator does not provide a 'throw' method")))
              (let ((raw-r (es-fn-call mfn it (es-args-1 value))))
                (let ((r (if is-async (ji-await-val raw-r) raw-r)))
                  (if (not (es-object-or-fn? r))
                      (es-throw-type-error "Iterator result is not an object"))
                  (if (es-to-bool (es-obj-get r "done"))
                      (let ((v (es-obj-get r "value")))
                        (if (or (= method "return") (rawget st "del-ret"))
                            (ji-gen-return st body is-async v)
                            (do (rawset st "del" nil)
                                (ji-gen-assign st v)
                                (ji-gen-resume st body is-async))))
                      (if is-async (ji-gen-wrap-res #t (es-obj-get r "value") #f) r)))))))))

(define (ji-gen-attach-step gen st body is-async dispose-items)
  (let ((ops (table)))
    (rawset st "pc" 0) (rawset st "done" #f) (rawset st "del" nil)
    (rawset st "yvals" nil) (rawset st "assign" nil) (rawset st "dispose" dispose-items)
    (rawset ops "next"
      (fn (gt ga)
        (ji-gen-run st body is-async (fn ()
          (if (rawget st "done")
              (ji-gen-wrap-res is-async ES-UNDEF #t)
              (do (if (= (rawget st "pc") 0) (rawset st "pc" 1))
                  (if (rawget st "del")
                      (let ((dr (ji-gen-step-del st body is-async ga)))
                        (if dr dr (ji-gen-resume st body is-async)))
                      (do (if (rawget st "yvals")
                              (es-arr-push (rawget st "yvals") (es-arg ga 0))
                              (ji-gen-assign st (es-arg ga 0)))
                          (ji-gen-resume st body is-async)))))))))
    (let ((fwd (fn (method ga)
                 (ji-gen-run st body is-async (fn ()
                   (ji-gen-forward st body is-async method (es-arg ga 0)))))))
      (rawset ops "return" (fn (gt ga) (fwd "return" ga)))
      (rawset ops "throw" (fn (gt ga) (fwd "throw" ga))))
    (rawset ops "async" is-async)
    (rawset gen "[[GenOps]]" ops)
    gen))

(define (ji-gen-attach-eager gen buf body body-env is-async)
  (let ((started (table)) (idx (table)) (ret-box (table)) (err-box (table)) (ops (table)) (exec (table)))
    (rawset started "v" #f) (rawset idx "i" 0) (rawset exec "v" #f)
    (rawset ret-box "v" ES-UNDEF) (rawset ret-box "has" #f)
    (rawset err-box "e" ES-UNDEF) (rawset err-box "has" #f)
    (let ((guard (fn (thunk)
                   (if (rawget exec "v")
                       (if is-async
                           (es-promise-reject (es-make-error "TypeError" "Generator is already running"))
                           (es-throw-type-error "Generator is already running"))
                       (thunk)))))
    (rawset ops "next"
      (fn (gt ga)
        (guard (fn ()
        (let ((run-body (fn ()
                          (if (not (rawget started "v"))
                              (do (rawset started "v" #t)
                                  (rawset exec "v" #t)
                                  (let-values ((ok rv) (pcall (fn () (ic-body body body-env))))
                                    (rawset exec "v" #f)
                                    (if ok
                                        (do (rawset ret-box "v" rv) (rawset ret-box "has" #t))
                                        (fail rv))))))))
          (if is-async
              (let-values ((ok err) (pcall run-body))
                (if (not ok) (do (rawset err-box "e" (es-normalize-err err)) (rawset err-box "has" #t))))
              (run-body))
          (let ((i (rawget idx "i")))
            (if (< i (es-arr-len buf))
                (do (rawset idx "i" (+ i 1)) (ji-gen-wrap-res is-async (es-obj-get buf i) #f))
                (if (and is-async (rawget err-box "has"))
                    (let ((ev (rawget err-box "e")))
                      (rawset err-box "has" #f) (rawset err-box "e" ES-UNDEF)
                      (es-promise-reject ev))
                    (let ((rv (if (rawget ret-box "has") (rawget ret-box "v") ES-UNDEF)))
                      (rawset ret-box "has" #f) (rawset ret-box "v" ES-UNDEF)
                      (ji-gen-wrap-res is-async rv #t))))))))))
    (rawset ops "return"
      (fn (gt ga)
        (guard (fn ()
        (rawset started "v" #t) (rawset idx "i" (es-arr-len buf)) (rawset ret-box "has" #f)
        (if is-async
            (let-values ((ok res) (pcall (fn ()
              (let ((pr (es-global-get "Promise")))
                (ji-await-val (es-fn-call (es-obj-get pr "resolve") pr (es-args-1 (es-arg ga 0))))))))
              (if ok (ji-gen-wrap-res #t res #t) (es-promise-reject (es-normalize-err res))))
            (ji-gen-wrap-res #f (es-arg ga 0) #t))))))
    (rawset ops "throw"
      (fn (gt ga)
        (guard (fn ()
        (rawset started "v" #t) (rawset idx "i" (es-arr-len buf)) (rawset ret-box "has" #f)
        (if is-async (es-promise-reject (es-arg ga 0)) (fail (es-err-wrap (es-arg ga 0))))))))
    (rawset ops "async" is-async)
    (rawset gen "[[GenOps]]" ops)
    gen)))

(define (ji-make-gen-fn name params code env is-async layout outer)
  (let ((base-proto (ji-gen-base-proto is-async)) (self-box (table))
        (stepped (ji-gen-scan code 1 #f))
        (has-using (ji-has-using? code 1))
        (is-strict (ji-fn-strict? layout env outer)) (fenv (ji-fn-env layout env)))
    (let ((f (ji-set-fn-proto
               (ji-fn-finish
                 (fn (raw-this args new-target)
                   (let ((this-val (ji-eff-this is-strict raw-this)) (state (if stepped (table) (es-arr-new))) (gen (es-obj-new-proto base-proto))
                         (tc (cell this-val JI-THIS #t))
                         (gc (cell state JI-GEN #t)) (agc (cell #t JI-ASYNC-GEN #t))
                         (nc (cell new-target JI-NEW-TARGET #t)))
                     (let ((base-env (list JI-NEW-TARGET nc (list JI-GEN gc (list JI-THIS tc fenv)))))
                       (let ((benv (if is-async (list JI-ASYNC-GEN agc base-env) base-env)))
                         (let ((body-env (ji-call-params args layout benv self-box is-strict)))
                           (let ((fp (es-obj-get (rawget self-box "f") "prototype")))
                             (es-set-proto gen (if (es-object-or-fn? fp) fp base-proto)))
                           (if stepped
                               (let ((items (if has-using (es-arr-new) nil)))
                                 (let ((dc (cell items JI-DISPOSE #t)))
                                   (let ((senv (if has-using (list JI-DISPOSE dc body-env) body-env)))
                                     (ji-gen-attach-step gen state (ji-hoist-finish code senv nil "generator") is-async items))))
                               (ji-gen-attach-eager gen state code body-env is-async)))))))
                 name params is-strict #f)
               (if is-async "AsyncGeneratorFunction.prototype" "GeneratorFunction.prototype"))))
      (let ((fp (es-obj-new-proto base-proto))) (es-def-data-desc f "prototype" fp #t #f #f))
      (rawset f ES-IS-CTOR #f) (rawset self-box "f" f) f)))

(define (ji-make-arrow params body expr-body env is-async outer)
  (let ((layout (ji-activation-layout params (if (= expr-body 1) (list body) body) "arrow"))
        (base-levels (ji-function-levels layout outer is-async #f))
        (code (ji-address-body body (= expr-body 1) layout base-levels))
        (saved-g (if ES-R (rawget ES-R "global") nil))
        (aenv (ji-fn-env layout env))
        ; An expression body owns no disposal scope. An enclosing
        ; function runs its own cleanup after the arrow returns.
        (tail (and (= expr-body 1) (not is-async) (ji-tail-call? code)))
        ; Arrows have no mapped arguments. Only eval and tail calls need strictness.
        (strict (and (or tail (get layout 5) (get layout 6))
                     (ji-fn-strict? layout env outer))))
    (let ((f (es-fn-wrap-native
               (fn (this-val args)
                 (let ((run (fn ()
                              (ji-with-global saved-g (fn ()
                                (let ((scope (ji-call-params args layout aenv nil strict)))
                                  (if (= expr-body 1)
                                      (if (and tail strict)
                                          (ji-tail-expr code scope)
                                          (ji-expr code scope))
                                      (ic-body code scope))))))))
                   (if is-async
                       (ji-async-result run)
                       (run))))
               ""
               (ji-fn-length params 1))))
      (if is-async (ji-set-fn-proto f "AsyncFunction.prototype") f))))

(define (ji-init-inst-privs this-val members i mtoks mvals)
  (if (<= i (len members))
      (let ((m (get members i)))
        (let ((mkind (get m 2)) (is-static (= (get m 5) 1)) (mv (rawget mvals i)))
          (if (and (not is-static) (not (= mv nil)) (or (= mkind "method") (= mkind "get") (= mkind "set")))
              (ji-priv-def this-val (rawget mtoks i) mkind mv)))
        (ji-init-inst-privs this-val members (+ i 1) mtoks mvals))))

(define (ji-init-inst-fields this-val members i env pmap mkeys mtoks mvals)
  (if (= i 1) (ji-init-inst-privs this-val members 1 mtoks mvals))
  (if (<= i (len members))
      (let ((m (get members i)))
        (let ((mkind (get m 2)) (val-node (get m 4)) (is-static (= (get m 5) 1)) (key-kind (get m 6)))
          (if (and (= mkind "field") (not is-static))
              (let ((key (rawget mkeys i))
                    (tc (cell this-val JI-THIS #t)) (ifc (cell #t JI-IN-FIELD #t)))
                (let ((val (if val-node (ji-expr val-node (list JI-IN-FIELD ifc (list JI-THIS tc env))) ES-UNDEF)))
                  (if (and val-node (= (kind key) "string")) (ji-set-fn-name val val-node key))
                  (if (ji-priv-key? key-kind)
                      (ji-priv-def this-val (rawget pmap key) "field" val)
                      (let ((sk (if (es-num? key) (es-to-str key) key)) (d (table)))
                        (rawset d "value" val) (rawset d "writable" #t)
                        (rawset d "enumerable" #t) (rawset d "configurable" #t)
                        (if (not (es-define-prop this-val sk d))
                            (es-throw-type-error "Cannot define property on non-extensible object"))))))))
        (ji-init-inst-fields this-val members (+ i 1) env pmap mkeys mtoks mvals))))

(define (ji-expr-named e env def-name)
  (if (and def-name (= (kind e) "table") (= (get e 1) "Class") (not (get e 2)))
      (ji-class-named e env def-name)
      (ji-expr e env)))

(define (ji-class cls-node env) (ji-class-named cls-node env nil))

(define (ji-init-static-fields ctor members i env pmap mkeys)
  (if (<= i (len members))
      (let ((m (get members i)))
        (let ((mkind (get m 2)) (val-node (get m 4)) (is-static (= (get m 5) 1)) (key-kind (get m 6)))
          (let ((hc (cell ctor JI-HOME #t)))
            (let ((menv (list JI-HOME hc env)))
              (cond ((= mkind "static-block")
                     (let ((tc (cell ctor JI-THIS #t)))
                       (ic-body val-node (ji-local-vars val-node (list JI-PARAMS nil (list JI-THIS tc menv))))))
                    ((and (= mkind "field") is-static)
                     (let ((key (rawget mkeys i))
                           (tc (cell ctor JI-THIS #t)) (ifc (cell #t JI-IN-FIELD #t)))
                       (let ((sv (if val-node (ji-expr val-node (list JI-IN-FIELD ifc (list JI-THIS tc menv))) ES-UNDEF)))
                         (if val-node (ji-set-fn-name sv val-node (ji-fn-name-from-key key #f)))
                         (if (ji-priv-key? key-kind)
                             (ji-priv-def ctor (rawget pmap key) "field" sv)
                             (es-obj-set ctor key sv)))))))))
        (ji-init-static-fields ctor members (+ i 1) env pmap mkeys))))

(define (ji-is-ctor? v)
  (cond ((not (es-fn? v)) #f)
        ((not (es-nil? (rawget v ES-BOUND-TARGET)))
         (do (js-tick) (ji-is-ctor? (rawget v ES-BOUND-TARGET))))
        ((and (es-proxy? v) (not (es-nil? (rawget v ES-PROXY-TARGET))))
         (do (js-tick) (ji-is-ctor? (rawget v ES-PROXY-TARGET))))
        (else (not (rawequal (rawget v ES-IS-CTOR) #f)))))

; The class environment starts at the private map. Private names all
; share that frame. Its parent holds the strict marker, and a named
; class adds an immutable binding above the map.
(define (ji-private-levels names i slots)
  (if (> i (len names)) slots
      (ji-private-levels names (+ i 1) (assoc slots (get names i) 1))))

(define (ji-address-class cls)
  (let ((base (list 1 (ji-private-levels (get cls 6) 1 (list)) nil #t))
        (outer (if (get cls 2) (ji-push-level base (get cls 2)) base)))
    (ji-address-members (get cls 5) 1 outer (ji-push-level outer JI-HOME) (list))))

; Methods and static fields have a home-object frame. Instance field
; initializers have the receiver and field marker directly above outer.
(define (ji-address-members members i outer home out)
  (if (> i (len members)) out
      (let ((m (get members i)) (kind (get m 2)) (value (get m 4)))
        (let ((node
                (cond ((= kind "static-block") m)
                      ((= kind "field")
                       (let ((scope (if (= (get m 5) 1) home outer)))
                         (list (get m 1) kind (get m 3)
                               (ji-address-expr value (ji-push-level (ji-push-level scope JI-THIS) "%js-field"))
                               (get m 5) (get m 6))))
                      ((and (= (get value 1) "FuncExpr") (not (get value 2)))
                       (list (get m 1) kind (get m 3) (ji-address-function value home) (get m 5) (get m 6)))
                      (else m))))
          (ji-address-members members (+ i 1) outer home (assoc out i node))))))

(define (ji-class-named cls-node env def-name)
  (let ((name (get cls-node 2)) (super-expr (get cls-node 3)) (ctor-node (get cls-node 4))
        (members (ji-address-class cls-node)) (mkeys (table)) (mtoks (table)) (mvals (table)) (pmap (table))
        (outer-pc (ic-lookup env JI-PRIV-MAP)))
    (if outer-pc (rawset pmap "%parent" (cell-get outer-pc)))
    (let ((pc (cell pmap JI-PRIV-MAP #t))
          (se (list JI-STRICT #t env))
          (cc (cell JI-TDZ (if name name "") #t)))
      (let ((cenv (list JI-PRIV-MAP pc se)))
        (let ((ctor-cenv (if name (list name cc cenv "const") cenv)))
          (let ((super-cls (if super-expr (ji-expr super-expr ctor-cenv) nil))
                (cname (if name name (if def-name def-name ""))))
            (if (and super-expr (not (es-null? super-cls)) (not (ji-is-ctor? super-cls)))
                (es-throw-type-error "Class extends value is not a constructor or null"))
            (let ((is-derived (and super-cls (not (es-null? super-cls))))
                  (super-proto (if (and super-cls (not (es-null? super-cls)))
                                   (let ((sp (es-obj-get super-cls "prototype")))
                                     (if (and (not (es-null? sp)) (not (es-object-or-fn? sp)))
                                         (es-throw-type-error "Class extends value does not have valid prototype property"))
                                     sp)
                                   (if (es-null? super-cls) ES-NULL nil))))
              (let ((ctor (if ctor-node
                              (let ((cparams (get ctor-node 3)) (cbody (get ctor-node 4))
                                    (layout (ji-activation-layout cparams cbody "constructor"))
                                    (needs-args (get layout 9)))
                                (es-fn-wrap (fn (this-val args new-target)
                                  (if (es-undef? new-target)
                                      (es-throw-type-error "Class constructor cannot be invoked without 'new'"))
                                  (if (not super-cls) (ji-init-inst-fields this-val members 1 ctor-cenv pmap mkeys mtoks mvals))
                                  (let ((tc (cell this-val JI-THIS #t)) (ac (cell (if needs-args (es-arguments-object args nil) nil) "arguments" #t))
                                        (nc (cell new-target JI-NEW-TARGET #t)) (sdc (cell #f JI-SUPER-DONE #t))
                                        (ifc (cell (if is-derived (fn (tv) (ji-init-inst-fields tv members 1 ctor-cenv pmap mkeys mtoks mvals)) nil) JI-INIT-FIELDS #t))
                                        (hc (cell (es-obj-get (cell-get cc) "prototype") JI-HOME #t)))
                                    (let ((base-cenv (list JI-HOME hc (list JI-NEW-TARGET nc (list JI-INIT-FIELDS ifc (ji-arguments-env layout ac (list JI-THIS tc ctor-cenv)))))))
                                      (let ((env2 (ji-call-params args layout (if super-expr (list JI-SUPER-DONE sdc base-cenv) base-cenv) nil #t)))
                                        (let ((rv (ic-body cbody env2)))
                                          (if (and super-expr (not (es-undef? rv)) (not (es-object-or-fn? rv)))
                                              (es-throw-type-error "Derived constructors may only return object or undefined"))
                                          (if (and super-expr (not (cell-get sdc)) (not (es-object-or-fn? rv)))
                                              (ji-uninitialized-this))
                                          (if (and super-expr (es-undef? rv)) (cell-get tc) rv)))))) cname (ji-fn-length cparams 1)))
                              (es-fn-wrap (fn (this-val args new-target)
                                (if (es-undef? new-target)
                                    (es-throw-type-error "Class constructor cannot be invoked without 'new'"))
                                (let ((parent-ctor (if super-expr (es-get-proto (cell-get cc)) nil)))
                                  (if (and super-expr (not (ji-is-ctor? parent-ctor)))
                                      (es-throw-type-error "Super constructor is not a constructor"))
                                  (let ((sr (if parent-ctor (es-new-with-target parent-ctor args new-target) ES-UNDEF)))
                                    (let ((eff-this (ji-super-this sr this-val parent-ctor)))
                                      (ji-init-inst-fields eff-this members 1 ctor-cenv pmap mkeys mtoks mvals) eff-this)))) cname 0))))
                (rawset ctor "[[Strict]]" #t)
                (let ((ds (es-get-descs ctor)))
                  (if (es-tbl? ds) (let ((pd (rawget ds "prototype"))) (if (es-tbl? pd) (rawset pd "writable" #f)))))
                (if super-proto (es-set-proto (es-obj-get ctor "prototype") super-proto))
                (if is-derived (es-set-proto ctor super-cls))
                (es-track-key (es-obj-get ctor "prototype") "constructor")
                (let ((names (get cls-node 6)))
                  (if (> (len names) 0)
                      (do (rawset pmap "%keys" names)
                          (ji-private-layout names 1 pmap))))
                (ji-class-members ctor (es-obj-get ctor "prototype") members 1 ctor-cenv mkeys mtoks mvals pmap)
                (cell-set! cc ctor)
                (ji-init-static-fields ctor members 1 ctor-cenv pmap mkeys)
                (let ((src (get cls-node 7)))
                  (if (es-str? src) (rawset ctor "[[SourceText]]" src)))
                ctor))))))))

(define (ji-class-members ctor proto members i env mkeys mtoks mvals pmap)
  (if (<= i (len members))
      (let ((m (get members i)))
        (let ((mkind (get m 2)) (key-kind (get m 6))
              (key (ji-property-name (get m 3) key-kind env))
              (val-node (get m 4)) (is-static (= (get m 5) 1)))
          (if (and is-static (= key "prototype"))
              (es-throw-type-error "Classes may not have a static property named 'prototype'"))
          (rawset mkeys i key)
          (let ((target (if is-static ctor proto)) (is-priv (ji-priv-key? key-kind))
                (hc (cell (if is-static ctor proto) JI-HOME #t)))
            (let ((menv (list JI-HOME hc env)))
              (cond ((or (= mkind "method") (= mkind "get") (= mkind "set"))
                     (let ((mv (ji-expr val-node menv)))
                       (if (and (es-tbl? mv) (not (= (get val-node 5) 1)))
                           (do (rawset mv ES-IS-CTOR #f)
                               (rawset mv "prototype" nil)
                               (let ((mds (es-get-descs mv))) (if (es-tbl? mds) (rawset mds "prototype" nil)))))
                       (ji-set-fn-name mv val-node (ji-fn-name-from-key key (cond ((= mkind "get") "get ") ((= mkind "set") "set ") (else #f))))
                       (if is-priv
                           (if is-static
                               (ji-priv-def ctor (rawget pmap key) mkind mv)
                               (do (rawset mtoks i (rawget pmap key))
                                   (rawset mvals i mv)))
                           (cond ((= mkind "get")
                                  (es-def-getter target key mv)
                                  (let ((d (rawget (es-ensure-descs target) key))) (if (es-tbl? d) (rawset d "enumerable" #f))))
                                 ((= mkind "set")
                                  (es-def-setter target key mv)
                                  (let ((d (rawget (es-ensure-descs target) key))) (if (es-tbl? d) (rawset d "enumerable" #f))))
                                 (else (es-def-non-enum target key mv))))))))
            (ji-class-members ctor proto members (+ i 1) env mkeys mtoks mvals pmap))))))

(define (ji-obj props env) (let ((o (es-obj-new))) (ji-obj-props o props 1 env) o))

(define (ji-obj-props o props i env)
  (if (<= i (len props))
      (let ((p (get props i)))
        (if (= (get p 1) "SpreadProp")
            (ji-copy-data-props o (ji-expr (get p 2) env) nil)
            (let ((key (ji-property-name (get p 2) (get p 4) env))
                  (pkind (get p 5)))
              ; Only method definitions create a home object. Ordinary
              ; values and arrows retain the surrounding method's super.
              (let ((val (if (ji-home-property? pkind)
                             (let ((hc (cell o JI-HOME #t)))
                               (ji-expr (get p 3) (list JI-HOME hc env)))
                             (ji-expr (get p 3) env))))
                (if (and (es-tbl? val) (or (= pkind "get") (= pkind "set") (and (= pkind "method") (not (= (get (get p 3) 5) 1)))))
                    (do (rawset val ES-IS-CTOR #f) (rawset val "prototype" nil)
                        (let ((mds (es-get-descs val))) (if (es-tbl? mds) (rawset mds "prototype" nil)))))
                (if (not (and (= pkind "init") (= (get p 4) 0) (= key "__proto__")))
                    (ji-set-fn-name val (get p 3) (ji-fn-name-from-key key (cond ((= pkind "get") "get ") ((= pkind "set") "set ") (else #f)))))
                (cond ((= pkind "get") (es-def-getter o key val))
                      ((= pkind "set") (es-def-setter o key val))
                      ((and (= pkind "init") (= (get p 4) 0) (= key "__proto__"))
                       (if (or (es-null? val) (es-object-or-fn? val)) (es-set-proto o val)))
                      (else (es-def-data-desc o key val #t #t #t))))))
        (ji-obj-props o props (+ i 1) env))))

(define (ji-arr elems env) (let ((a (es-arr-new))) (ji-arr-elems a elems 1 env) a))

(define (ji-arr-elems a elems i env)
  (if (<= i (len elems))
      (let ((el (get elems i)))
        (cond ((= (get el 1) "Spread") (let ((items (es-to-iterable-arr (ji-expr (get el 2) env)))) (es-arr-copy-into a items 0 (es-arr-len items))))
              ((= (get el 1) "Hole") (rawset a "length" (+ (es-arr-len a) 1)))
              (else (es-arr-push a (ji-expr el env))))
        (ji-arr-elems a elems (+ i 1) env))))

(define (ji-tmpl parts i env acc)
  (if (> i (len parts)) acc (ji-tmpl parts (+ i 1) env (.. acc (es-to-str (ji-expr (get parts i) env))))))

; The index and tail position belong to the syntax. Only the final
; operand contributes a result or inherits the surrounding tail position.
(define (ji-seq exprs i env tail)
  (cond ((> i (len exprs)) ES-UNDEF)
        ((= i (len exprs))
         (if tail (ji-tail-expr (get exprs i) env) (ji-expr (get exprs i) env)))
        (else
         (if tail (js-tick))
         (ji-expr (get exprs i) env)
         (ji-seq exprs (+ i 1) env tail))))
