;; legacy: mutates
;; js2-class.qc: classes in the staged JS interpreter (stage 2 of js-interp2.qc), written to the
; binding-time rules of /home/user/js-staged-design.md. js-interp2's dispatch calls its entries:
; jc-class (a Class node, as an expression or a declaration's value), jc-decl-stmt and jc-scope-class
; (a ClassDecl), jc-member, jc-call-member and jc-super-call (super), jc-priv-in? and jc-priv-in
; (#x in o), jc-assign-special and jc-update-special (private and super targets), jc-named-expr (the
; naming of anonymous functions and classes), jc-new-target and jc-meta (new.target).
;
; The static facts are walked in step with the static member list: jc-members and jc-pass recurse
; over the class's AST members by static index, and the member records live in one run-time table
; (JC-RECS), indexed by member position, so no walk depends on a run-time value. The private names are the class's own
; list (the parser's sixth child of a Class node), bound under "%priv:" keys. AST is never stored in
; a run-time table: a member record is a table of run-time values (its key, name, private token,
; closure), and a method, field initializer, static block or constructor is a fn closing over the
; static AST and environment, as jt-fn-value's functions are. A class's environment carries its
; members and records (JC-CLS), its constructor (JC-FN) and its home object (JC-HOME) as cells or
; markers, and JC-DERIVED marks a derived constructor, whose `this` is in its temporal dead zone
; until super() returns. Private names are environment entries "#x" whose cells hold a token made
; per class evaluation; an object's private members sit in a bag keyed by the token.

(define JI-NT-STACK (table))
(define JC-HOME "%js2-home")
(define JC-FN "%js2-fn")
(define JC-CLS "%js2-cls")
(define JC-RECS "%js2-recs")
(define JC-PRIVS "%js2-privs")
(define JC-DERIVED "%js2-derived")
(define JC-NEW-TARGET "%js2-nt")

(define STRUCTURAL
  '("jc-assign-special" "jc-block-rec" "jc-call-member" "jc-class" "jc-class-build" "jc-class-in"
    "jc-ctor-base" "jc-ctor-code" "jc-ctor-derived" "jc-ctor-env" "jc-decl-stmt" "jc-default-base"
    "jc-default-derived" "jc-def-member" "jc-define-field" "jc-derived-result" "jc-field-fn"
    "jc-field-rec" "jc-init-inst" "jc-key-name" "jc-marker"
    "jc-member" "jc-member-def" "jc-members" "jc-meta" "jc-method-def" "jc-method-value"
    "jc-named-expr" "jc-new-target" "jc-pass" "jc-pass-member?" "jc-pm-rec" "jc-prefix"
    "jc-priv-assign" "jc-priv-env" "jc-priv-fill"
    "jc-priv-in" "jc-priv-in?" "jc-priv-table" "jc-priv-tok" "jc-priv?"
    "jc-run-member" "jc-scope-class" "jc-special-member?" "jc-super-base" "jc-super-call"
    "jc-super-get" "jc-super-obj?" "jc-super-set" "jc-super-update" "jc-this-check" "jc-update-special"
    "jc-logical-op?"))

(define BT-SIGS
  '(
  ("jc-assign-special" S S S S)
  ("jc-block-rec" S S D)
  ("jc-call-member" S S S)
  ("jc-class" S S D)
  ("jc-class-build" S S D D S D)
  ("jc-class-in" S S D D)
  ("jc-ctor-base" S S S D D)
  ("jc-ctor-code" S S S)
  ("jc-ctor-derived" S S S D)
  ("jc-ctor-env" S D D D S S)
  ("jc-decl-stmt" S S)
  ("jc-default-base" S D D)
  ("jc-default-derived" S D)
  ("jc-def-member" D D S D)
  ("jc-define-field" D D D D S S)
  ("jc-derived-result" D D)
  ("jc-field-fn" S S)
  ("jc-field-rec" S D S S D S D)
  ("jc-init-inst" D S)
  ("jc-key-name" D S)
  ("jc-logical-op?" S)
  ("jc-marker" S S)
  ("jc-member" S S)
  ("jc-member-def" S S D S D D D)
  ("jc-members" S S D S D D D)
  ("jc-meta" S S)
  ("jc-method-def" S S D D S S D S D)
  ("jc-method-value" S S D)
  ("jc-named-expr" S S D)
  ("jc-pass" D S S D S S)
  ("jc-pass-member?" S S S)
  ("jc-pm-rec" D S D)
  ("jc-prefix" S)
  ("jc-priv-assign" S S S S)
  ("jc-priv-env" S S D S)
  ("jc-priv-fill" S S D)
  ("jc-priv-table" S)
  ("jc-priv-in" S S)
  ("jc-priv-in?" S S)
  ("jc-priv-tok" S S)
  ("jc-priv?" D S S)
  ("jc-run-member" D S D S)
  ("jc-scope-class" S S S S D D D D)
  ("jc-special-member?" S S)
  ("jc-super-base" S)
  ("jc-super-call" S S)
  ("jc-super-get" S S)
  ("jc-super-obj?" S)
  ("jc-super-set" S S S S)
  ("jc-super-update" S S S S)
  ("jc-new-target" S)
  ("jc-this-check" D S)
  ("jc-update-special" S S S S)))

; ---- names, keys and the private-name predicate ----

(define (jc-super-obj? x) (= (jt-tag x) "Super"))

; Whether a member or property key is a private name: a non-computed key "#x".
(define (jc-priv? key comp)
  (and (= comp 0) (= (kind key) "string") (= (js-str-char-at key 0) "#")))

; The static member or expression is one the class machinery handles: a super property, or a
; private name (its object and key come from the environment's private names).
(define (jc-special-member? e env)
  (and (= (jt-tag e) "Member") (or (jc-super-obj? (get e 2)) (jc-priv? (get e 3) (get e 4) env))))

(define (jc-prefix kind) (cond ((= kind "get") "get ") ((= kind "set") "set ") (else nil)))

; The name of a function defined under a property key (a string, or a symbol's description), with
; a prefix ("get " or "set "), or nil when the key has none.
(define (jc-key-name key prefix)
  (let ((base (cond ((= (kind key) "string") key)
                    ((es-sym? key)
                     (let ((d (rawget key ES-SYM-DESC)))
                       (if (or (es-undef? d) (= d nil)) "" (.. "[" d "]"))))
                    (else nil))))
    (if base (if prefix (.. prefix base) base) nil)))

(define (jc-logical-op? op) (or (= op "&&=") (or (= op "||=") (= op "??="))))

; ---- private names: a token per name and class evaluation, a bag per object keyed by token ----

; The private names of a class (its list "#x" tags, from index i on): each is bound under "%priv:#x"
; to the cell of the class's token table, where the name's token is made (jc-priv-fill).
(define (jc-priv-env privs i pcell env)
  (if (> i (len privs))
      env
      (jc-priv-env privs (+ i 1) pcell (ic-extend env (.. "%priv:" (get privs i)) pcell))))

(define (jc-priv-table privs)
  (let ((ptab (table))) (do (jc-priv-fill privs 1 ptab) ptab)))

(define (jc-priv-fill privs i ptab)
  (if (> i (len privs))
      nil
      (do (rawset ptab (get privs i) (table))
          (jc-priv-fill privs (+ i 1) ptab))))

(define (jc-priv? key comp env)
  (if (= comp 0) (ic-has? env (.. "%priv:" key)) #f))

(define (jc-priv-tok key env)
  (let ((tab (cell-get (ic-lookup env (.. "%priv:" key)))))
    (rawget tab key)))

(define (jc-priv-in? e env)
  (and (= (get e 2) "in") (= (jt-tag (get e 3)) "PrivStr")))

(define (jc-priv-in e env)
  (let ((tok (jc-priv-tok (get (get e 3) 2) env)))
    (es-priv-has (jt-expr (get e 4) env) tok)))

; ---- member access: super properties and private names ----

(define (jc-super-base env)
  (es-get-proto (cell-get (ic-lookup env JC-HOME))))

(define (jc-super-get e env)
  (es-obj-get-recv (jc-super-base env) (jt-member-key e env) (jt-this env)))

(define (jc-member e env)
  (if (jc-super-obj? (get e 2))
      (jc-super-get e env)
      (let ((obj (jt-expr (get e 2) env)))
        (es-priv-get obj (jc-priv-tok (get e 3) env) (get e 3)))))

; A call of a member: super.m(...) calls with this, obj.#m(...) with obj.
(define (jc-call-member callee args env)
  (if (jc-super-obj? (get callee 2))
      (let ((f (jc-super-get callee env)))
        (es-fn-call f (jt-this env) (jt-args args 1 env (es-arr-new))))
      (let ((obj (jt-expr (get callee 2) env)))
        (let ((f (es-priv-get obj (jc-priv-tok (get callee 3) env) (get callee 3))))
          (es-fn-call f obj (jt-args args 1 env (es-arr-new)))))))

(define (jc-super-set op target ve env)
  (let ((base (jc-super-base env)) (this (jt-this env)) (key (jt-prop-key (jt-member-key target env))))
    (cond ((= op "=")
           (let ((v (jt-expr ve env))) (do (es-obj-set-recv base key v this #t) v)))
          ((jc-logical-op? op)
           (let ((old (es-obj-get-recv base key this)))
             (if (jt-keep? op old)
                 old
                 (let ((v (jt-expr ve env))) (do (es-obj-set-recv base key v this #t) v)))))
          (else
           (let ((old (es-obj-get-recv base key this)))
             (let ((v (es-assign-op op old (jt-expr ve env))))
               (do (es-obj-set-recv base key v this #t) v)))))))

(define (jc-priv-assign op target ve env)
  (let ((obj (jt-expr (get target 2) env)) (key (get target 3)))
    (let ((tok (jc-priv-tok key env)))
      (cond ((= op "=") (es-priv-set obj tok key (jt-expr ve env)))
            ((jc-logical-op? op)
             (let ((old (es-priv-get obj tok key)))
               (if (jt-keep? op old) old (es-priv-set obj tok key (jt-expr ve env)))))
            (else
             (let ((old (es-priv-get obj tok key)))
               (es-priv-set obj tok key (es-assign-op op old (jt-expr ve env)))))))))

(define (jc-assign-special op target ve env)
  (if (jc-super-obj? (get target 2))
      (jc-super-set op target ve env)
      (jc-priv-assign op target ve env)))

(define (jc-super-update op prefix target env)
  (let ((base (jc-super-base env)) (this (jt-this env)) (key (jt-prop-key (jt-member-key target env))))
    (let ((old (es-to-numeric (es-obj-get-recv base key this))))
      (let ((nv (es-update-val op old)))
        (do (es-obj-set-recv base key nv this #t)
            (if (= prefix 1) nv old))))))

(define (jc-update-special op prefix target env)
  (if (jc-super-obj? (get target 2))
      (jc-super-update op prefix target env)
      (let ((obj (jt-expr (get target 2) env)) (key (get target 3)))
        (let ((tok (jc-priv-tok key env)))
          (let ((old (es-to-numeric (es-priv-get obj tok key))))
            (let ((nv (es-update-val op old)))
              (do (es-priv-set obj tok key nv)
                  (if (= prefix 1) nv old))))))))

; ---- new.target and this ----

(define (jc-new-target env)
  (let ((c (ic-lookup env JC-NEW-TARGET))) (if c (cell-get c) ES-UNDEF)))

(define (jc-meta e env)
  (if (= (get e 2) "new.target")
      (jc-new-target env)
      (fail "js2: import.meta is not in stage 2")))

; The value of `this` in a derived constructor is read only after super() returned.
(define (jc-this-check v env)
  (if (and (ic-has? env JC-DERIVED) (= v JT-TDZ))
      (es-throw-ref-error "Must call super constructor in derived class before accessing 'this' or returning from derived constructor")
      v))

; ---- named evaluation: a function or class value named by a run-time name (or none) ----

(define (jc-named-expr e env nm)
  (cond ((and (= (jt-tag e) "Class") (not (get e 2))) (jc-class e env nm))
        ((jt-anon-fn? e) (if nm (jt-fn-value e env nm) (jt-expr e env)))
        (else (jt-expr e env))))

; ---- functions: methods, field initializers, static blocks ----

; A method's function value (not a constructor), named nm.
(define (jc-method-value fe env nm)
  (if (or (= (get fe 5) 1) (= (get fe 6) 1))
      (fail "js2: generator and async methods are not in stage 2")
      (es-fn-wrap-native (fn (raw args) (jt-invoke (get fe 3) (get fe 4) #f env raw args))
                         (jt-name nm) (jt-fn-length (get fe 3) 1))))

; A field initializer: a function of its receiver and its name, run in the field's environment.
(define (jc-field-fn init fenv)
  (fn (tv nm)
    (let ((tc (cell tv JT-THIS #f)))
      (jc-named-expr init (ic-extend fenv JT-THIS tc) nm))))

; A static block's record: its body run with the class as `this`.
(define (jc-block-rec body cenv fobj)
  (let ((r (table)) (home (cell fobj JC-HOME #f)))
    (do (rawset r "f" (fn (tv nm)
                        (let ((tc (cell tv JT-THIS #f)))
                          (jt-body-run (list) body (ic-extend (ic-extend cenv JC-HOME home) JT-THIS tc)))))
        r)))

; A field's record: its key, its name, its private token (or nil) and its initializer (or nil).
(define (jc-field-rec init key comp priv target cenv ptab)
  (let ((r (table)) (home (cell target JC-HOME #f)))
    (let ((fenv (ic-extend cenv JC-HOME home)))
    (do (if (= comp 1) (do (rawset r "k" key) (rawset r "n" (jc-key-name key nil))) nil)
        (if priv (rawset r "t" (rawget ptab key)) nil)
        (if init (rawset r "f" (jc-field-fn init fenv)) nil)
        r))))

; An instance private method's record: installed on each instance before its fields.
(define (jc-pm-rec tok kind mv)
  (let ((r (table)))
    (do (rawset r "t" tok) (rawset r "k" kind) (rawset r "v" mv) r)))

; A public method or accessor, defined on target, non-enumerable (as the object literal's are not).
(define (jc-def-member target key kind mv)
  (cond ((= kind "get") (do (es-def-getter target key mv) (es-hide-member target key)))
        ((= kind "set") (do (es-def-setter target key mv) (es-hide-member target key)))
        (else (es-def-non-enum target key mv))))

(define (jc-method-def m i recs key priv is-static target cenv ptab)
  (let ((kind (get m 2)))
    (let ((home (cell target JC-HOME #f)))
      (let ((mv (jc-method-value (get m 4) (ic-extend cenv JC-HOME home) (jc-key-name key (jc-prefix kind)))))
        (cond ((not priv) (jc-def-member target key kind mv))
              (is-static (es-priv-def target (rawget ptab key) kind mv))
              (else (rawset recs i (jc-pm-rec (rawget ptab key) kind mv))))))))

(define (jc-member-def m i recs cenv fobj proto ptab)
  (if (= (get m 2) "static-block")
      (rawset recs i (jc-block-rec (get m 4) cenv fobj))
      (let ((is-static (= (get m 5) 1)) (comp (get m 6)))
        (let ((target (if is-static fobj proto))
              (key (if (= comp 1) (jt-prop-key (jt-expr (get m 3) cenv)) (get m 3))))
          (let ((priv (jc-priv? (get m 3) comp cenv)))
            (do (if (and is-static (= key "prototype"))
                    (es-throw-type-error "Classes may not have a static property named 'prototype'")
                    nil)
                (if (= (get m 2) "field")
                    (rawset recs i (jc-field-rec (get m 4) key comp priv target cenv ptab))
                    (jc-method-def m i recs key priv is-static target cenv ptab))))))))

; The members from index i on: each defines its method, or sets its record cell.
(define (jc-members ms i recs cenv fobj proto ptab)
  (if (> i (len ms))
      nil
      (do (jc-member-def (get ms i) i recs cenv fobj proto ptab)
          (jc-members ms (+ i 1) recs cenv fobj proto ptab))))

; ---- records: run at construction (private methods, then fields) and at definition (statics) ----

; Whether member m takes part in the pass of mode: "priv" (an instance private method or accessor),
; "field" (an instance field) or "static" (a static field or static block).
(define (jc-pass-member? m mode cenv)
  (let ((is-static (= (get m 5) 1)))
    (cond ((= mode "static") (and is-static (or (= (get m 2) "field") (= (get m 2) "static-block"))))
          ((= mode "priv")
           (and (not is-static) (jc-priv? (get m 3) (get m 6) cenv)
                (or (= (get m 2) "method") (= (get m 2) "get") (= (get m 2) "set"))))
          ((= mode "field") (and (not is-static) (= (get m 2) "field")))
          (else #f))))

; A field's definition on this: its value from its initializer (if the member has one), under its
; key, or as a private field of its token when priv.
(define (jc-define-field this rec key name init priv)
  (let ((val (if init ((rawget rec "f") this name) ES-UNDEF)))
    (if priv
        (es-priv-def this (rawget rec "t") "field" val)
        (es-def-enum this key val))))

; A member's record run at a pass: a static block's body, a field's definition, or an instance
; private method's installation. The member decides which, as the pass's mode and its kind are static.
(define (jc-run-member this m rec cenv)
  (cond ((= (get m 2) "static-block") (do ((rawget rec "f") this nil) nil))
        ((= (get m 2) "field")
         (if (= (get m 6) 1)
             (jc-define-field this rec (rawget rec "k") (rawget rec "n") (get m 4) #f)
             (jc-define-field this rec (get m 3) (jc-key-name (get m 3) nil) (get m 4) (jc-priv? (get m 3) 0 cenv))))
        (else (es-priv-def this (rawget rec "t") (rawget rec "k") (rawget rec "v")))))

; The members from index i on that take part in the pass of mode: their records run in order.
(define (jc-pass this ms i recs mode cenv)
  (if (> i (len ms))
      nil
      (let ((m (get ms i)))
        (do (if (jc-pass-member? m mode cenv) (jc-run-member this m (rawget recs i) cenv) nil)
            (jc-pass this ms (+ i 1) recs mode cenv)))))

(define (jc-marker env key)
  (cond ((not env) nil)
        ((= (get env 1) key) (get env 2))
        (else (jc-marker (get env 3) key))))

; The instance's private methods, then its fields, as its class's pass runs them.
(define (jc-init-inst this env)
  (let ((ms (jc-marker env JC-CLS)) (recs (cell-get (ic-lookup env JC-RECS))))
    (do (jc-pass this ms 1 recs "priv" env)
        (jc-pass this ms 1 recs "field" env))))

; ---- constructors ----

; A base class's constructor body: the instance's fields, then the body with `this` bound.
(define (jc-ctor-base ps body env raw args)
  (if (es-no-new-target?)
      (es-throw-type-error "Class constructor cannot be invoked without 'new'")
      (let ((nc (cell (rawget JI-NT-STACK "v") JC-NEW-TARGET #f)) (tc (cell raw JT-THIS #t)))
        (let ((fenv (ic-extend (ic-extend env JC-NEW-TARGET nc) JT-THIS tc)))
          (do (jc-init-inst raw fenv)
              (jt-args-stage ps body #f fenv args))))))

; A derived class's constructor body: `this` is in its TDZ until super() binds it.
(define (jc-ctor-derived ps body env args)
  (if (es-no-new-target?)
      (es-throw-type-error "Class constructor cannot be invoked without 'new'")
      (let ((nc (cell (rawget JI-NT-STACK "v") JC-NEW-TARGET #f)) (tc (cell JT-TDZ JT-THIS #t)))
        (let ((fenv (ic-extend (ic-extend env JC-NEW-TARGET nc) JT-THIS tc)))
          (jc-derived-result (jt-args-stage ps body #f fenv args) tc)))))

(define (jc-derived-result rv tc)
  (cond ((es-object-or-fn? rv) rv)
        ((es-undef? rv)
         (let ((v (cell-get tc)))
           (if (= v JT-TDZ)
               (es-throw-ref-error "Must call super constructor in derived class before accessing 'this' or returning from derived constructor")
               v)))
        (else (es-throw-type-error "Derived constructors may only return object or undefined"))))

(define (jc-default-base env raw args)
  (if (es-no-new-target?)
      (es-throw-type-error "Class constructor cannot be invoked without 'new'")
      (do (jc-init-inst raw env) raw)))

(define (jc-default-derived env args)
  (if (es-no-new-target?)
      (es-throw-type-error "Class constructor cannot be invoked without 'new'")
      (let ((parent (es-get-proto (cell-get (ic-lookup env JC-FN)))))
        (let ((sr (es-new-with-target parent args (rawget JI-NT-STACK "v"))))
          (do (jc-init-inst sr env) sr)))))

; super(...args): the parent constructs `this` for new.target, then this is bound and the fields run.
(define (jc-super-call e env)
  (let ((parent (es-get-proto (cell-get (ic-lookup env JC-FN)))) (tc (ic-lookup env JT-THIS)) (nc (ic-lookup env JC-NEW-TARGET)))
    (let ((args (jt-args (get e 3) 1 env (es-arr-new))))
      (let ((sr (es-new-with-target parent args (cell-get nc))))
        (if (not (= (cell-get tc) JT-TDZ))
            (es-throw-ref-error "Super constructor may only be called once")
            nil)
        (do (cell-set! tc sr) (jc-init-inst sr env) sr)))))

(define (jc-ctor-code e envc hasx)
  (let ((ctor (get e 4)))
    (cond ((and ctor hasx) (fn (raw args) (jc-ctor-derived (get ctor 3) (get ctor 4) envc args)))
          (ctor (fn (raw args) (jc-ctor-base (get ctor 3) (get ctor 4) envc raw args)))
          (hasx (fn (raw args) (jc-default-derived envc args)))
          (else (fn (raw args) (jc-default-base envc raw args))))))

(define (jc-ctor-env env2 hc fc rcell ms hasx)
  (let ((e (ic-extend (ic-extend (ic-extend (ic-extend env2 JC-HOME hc) JC-FN fc) JC-RECS rcell) JC-CLS ms)))
    (if hasx (ic-extend e JC-DERIVED #t) e)))

; The prototype parent of a class extending sc: null, or sc's prototype (which must be an object).
; A class's evaluation after its heritage: the constructor, then the prototype's members, the class
; binding, and the static elements.
(define (jc-class-build e env1 cc def-name hasx sc)
  (let ((ms (get e 5)) (ctor (get e 4)) (cname (get e 2)))
    (let ((ptab (jc-priv-table (get e 6))))
    (do (let ((pcell (cell ptab JC-PRIVS #f)) (pp (if hasx (es-heritage sc) nil)))
          (let ((env2 (jc-priv-env (get e 6) 1 pcell env1)))
            (let ((recs (table)) (fc (cell ES-UNDEF JC-FN #t)) (hc (cell ES-UNDEF JC-HOME #t)))
              (let ((rcell (cell recs JC-RECS #f)))
                (let ((envc (jc-ctor-env env2 hc fc rcell ms hasx)))
                  (let ((fobj (es-fn-wrap (jc-ctor-code e envc hasx) (jt-name (if cname cname def-name))
                                          (if ctor (jt-fn-length (get ctor 3) 1) 0))))
                    (let ((proto (es-obj-get fobj "prototype")))
                      (do (cell-set! fc fobj)
                          (cell-set! hc proto)
                          (if hasx (es-set-proto proto pp) nil)
                          (if (and hasx (not (es-null? sc))) (es-set-proto fobj sc) nil)
                          (rawset fobj "[[Strict]]" #t)
                          (es-freeze-proto fobj)
                          (jc-members ms 1 recs envc fobj proto ptab)
                          (if cc (cell-set! cc fobj) nil)
                          (jc-pass fobj ms 1 recs "static" envc)
                          fobj))))))))))))

(define (jc-class-in e env1 cc def-name)
  (if (get e 3)
      (let ((sc (jt-expr (get e 3) env1)))
        (jc-class-build e env1 cc def-name #t sc))
      (jc-class-build e env1 cc def-name #f nil)))

; A class: its name, if it has one, is a constant in its own scope, in its TDZ until the class is made.
(define (jc-class e env def-name)
  (if (get e 2)
      (let ((cc (cell JT-TDZ (get e 2) #t)))
        (jc-class-in e (jt-mark JT-STRICT #t (jt-lex-marks (get e 2) "const" (ic-extend env (get e 2) cc))) cc def-name))
      (jc-class-in e (jt-mark JT-STRICT #t env) nil def-name)))

; A class declaration: its binding in the scope is a let-like cell (scope-cells does that), set here.
(define (jc-decl-stmt s env)
  (let ((cls (get s 2)))
    (jt-decl-set (get cls 2) (jc-class cls env nil) env)))

; The scope cells of a class declaration at index i of stmts: a let-like cell in its TDZ.
(define (jc-scope-class stmts i env top ret brk cont last)
  (let ((n (get (get (get stmts i) 2) 2)))
    (let ((c (cell JT-TDZ n #t)))
      (jt-scope-cells stmts (+ i 1) (jt-lex-marks n "let" (ic-extend env n c)) top ret brk cont last))))
