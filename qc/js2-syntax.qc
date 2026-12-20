;; legacy: mutates
; js2-syntax.qc: the staged JS interpreter beyond stage 1 (js-interp2.qc), written to the binding-time
; rules of /home/user/js-staged-design.md over the same environment and escapes. It holds: switch
; (fallthrough, default, one lexical scope for all cases), for-in, for-of (the iterator protocol,
; closed on break, return and throw), destructuring (declarations, parameters, assignments, for
; heads, catch parameters: array and object patterns, defaults, rest, holes), object literal accessors
; and spread properties, optional chaining, RegExp literals, new.target. Logical assignment, the
; comma, exponentiation, tagged templates (the parser's calls) and spread arguments are stage 1's.
;
; Destructuring binds a pattern by one walker in four modes, a static fact of each call site:
; "cell" creates the pattern's names as cells of the environment it returns (parameters, catch
; parameters, let and const loop heads), "const" the same with the constant marks, "init" sets the
; declared cells (declarations, var heads), "put" stores through assignment targets. Iteration
; records and key lists are run-time data (tables, arrays), never AST.

(define STRUCTURAL
  '("jt-copy-back" "jt2-accessor" "jt2-obj-prop" "jt2-excluded?" "jt2-default-expr" "jt2-arr-elems" "jt2-bind" "jt2-bind-arr" "jt2-bind-name" "jt2-bind-obj" "jt2-const-mark" "jt2-params-set" "jt2-loop-set" "jt2-iter-with" "jt2-switch-run"
    "jt2-call-with" "jt2-case-cells" "jt2-case-fns" "jt2-case-find" "jt2-case-run" "jt2-chain" "jt2-copy-props" "jt2-copy-spread" "jt2-default" "jt2-default-index"
    "jt2-forin" "jt2-forin-add" "jt2-forin-keys" "jt2-forin-loop" "jt2-forof" "jt2-forof-tf" "jt2-forof-thunk" "jt2-outer-names" "jt2-with" "jt2-direct-eval" "jt2-scope-obj" "jt2-eval-names" "jt2-eval-define"
    "jt2-forof-loop" "jt2-has-key" "jt2-head-mode" "jt2-init-prop" "jt2-iter-close"
    "jt2-iter-close-quiet" "jt2-iter-open" "jt2-iter-rest" "jt2-iter-step"
    "jt2-list-names" "jt2-list-props" "jt2-name-of" "jt2-new-target-env"
    "jt2-obj-props" "jt2-obj-rest" "jt2-opt-short" "jt2-pat-names" "jt2-pat-names-rest"
    "jt2-prop" "jt2-prop-key" "jt2-prop-value" "jt2-put-member" "jt2-regexp" "jt2-short"
    "jt2-stmt-cells" "jt2-switch" "jt2-to-obj" "jt2-assign-pat" "jt2-param-names" "jt2-params-cells" "jt2-catch-cells" "jt2-head-cells" "jt2-lex-cells" "jt2-case-cells" "jt2-stmt-cells"
    "jt2-simple-params?" "jt2-simple-name" "jt2-simple-cells"))

; Binding-time declarations (as js-interp2.qc's): S = static, D = dynamic.
(define BT-SIGS
  '(
  ("jt-copy-back" S S S)
  ("jt2-arr-elems" S S S D S S)
  ("jt2-accessor" D)
  ("jt2-assign-pat" S S S)
  ("jt2-bind" S D S S)
  ("jt2-bind-arr" S D S S)
  ("jt2-bind-name" S D S S)
  ("jt2-params-set" S S D S)
  ("jt2-simple-params?" S S)
  ("jt2-simple-name" S)
  ("jt2-simple-cells" S S S D S)
  ("jt2-loop-set" S D S)
  ("jt2-iter-with" S S D D D S D)
  ("jt2-switch-run" D S S D D)
  ("jt2-param-names" S S S)
  ("jt2-params-cells" S S S S D S)
  ("jt2-catch-cells" S S S D S D D D D)
  ("jt2-head-cells" S S S S D D D S D)
  ("jt2-case-cells" S S S S D D D)
  ("jt2-stmt-cells" S S S S S D D D)
  ("jt2-lex-cells" S S S S S S D D D)
  ("jt2-const-mark" S S S)
  ("jt2-bind-obj" S D S S)
  ("jt2-call-with" D D S S)
  ("jt2-case-fns" S S S)
  ("jt2-case-find" D S S S S)
  ("jt2-case-run" S S D S D D D D)
  ("jt2-chain" S S)
  ("jt2-copy-props" D D D D)
  ("jt2-copy-spread" D D)
  ("jt2-default" S D S S)
  ("jt2-default-expr" S S S)
  ("jt2-default-index" S S)
  ("jt2-forin" S S D S)
  ("jt2-forin-add" D D D D)
  ("jt2-forin-keys" D D D)
  ("jt2-forin-loop" S D D S D S)
  ("jt2-forof-tf" S S D D S D S)
  ("jt2-forof-thunk" S D S D D S)
  ("jt2-outer-names" S S)
  ("jt2-with" S S D D D D)
  ("jt2-direct-eval" D S)
  ("jt2-scope-obj" S)
  ("jt2-eval-names" S S)
  ("jt2-eval-define" D S S)
  ("jt2-forof" S S D S)
  ("jt2-forof-loop" S D S D S)
  ("jt2-has-key" D D)
  ("jt2-head-mode" S)
  ("jt2-init-prop" D S S)
  ("jt2-iter-close" D)
  ("jt2-iter-close-quiet" D)
  ("jt2-iter-open" D)
  ("jt2-iter-rest" D)
  ("jt2-iter-step" D)
  ("jt2-list-names" S S S)
  ("jt2-list-props" S S S)
  ("jt2-name-of" S)
  ("jt2-obj-props" S S S D S S D)
  ("jt2-obj-prop" S S S D S S D D)
  ("jt2-excluded?" D D)
  ("jt2-obj-rest" D D)
  ("jt2-opt-short" S D S)
  ("jt2-pat-names" S S)
  ("jt2-pat-names-rest" S S)
  ("jt2-prop" D S S)
  ("jt2-prop-key" S S)
  ("jt2-prop-value" S D D S)
  ("jt2-put-member" S D S)
  ("jt2-regexp" S)
  ("jt2-short" S)
  ("jt2-switch" S S D D D)
  ("jt2-to-obj" D)))

; ---- the names a pattern binds (static): a binding pattern (a name, or a pattern node) or an
; assignment target (an Ident node, a member, or a target pattern), added to acc without repeats.

(define (jt2-pat-names p acc)
  (let ((tag (jt-tag p)))
    (cond ((= (kind p) "string") (jt-add p acc))
          ((= tag "Ident") (jt-add (get p 2) acc))
          ((or (= tag "DefaultPat") (= tag "DefaultTarget")) (jt2-pat-names (get p 2) acc))
          ((= tag "Rest") (jt2-pat-names (get p 2) acc))
          ((or (= tag "ArrPat") (= tag "ArrTarget")) (jt2-pat-names-rest (get p 3) (jt2-list-names (get p 2) 1 acc)))
          ((or (= tag "ObjPat") (= tag "ObjTarget")) (jt2-pat-names-rest (get p 3) (jt2-list-props (get p 2) 1 acc)))
          (else acc))))

(define (jt2-pat-names-rest rest acc) (if rest (jt2-pat-names rest acc) acc))

(define (jt2-list-names elems i acc)
  (if (> i (len elems)) acc (jt2-list-names elems (+ i 1) (jt2-pat-names (get elems i) acc))))

(define (jt2-list-props props i acc)
  (if (> i (len props)) acc (jt2-list-props props (+ i 1) (jt2-pat-names (get (get props i) 3) acc))))

; A names-of-a-body copy-back: each for-let name's value after an iteration goes to the loop's cell.
(define (jt-copy-back names outer ienv)
  (if (not names)
      nil
      (do (cell-set! (ic-lookup outer (get names 1)) (cell-get (ic-lookup ienv (get names 1))))
          (jt-copy-back (get names 2) outer ienv))))

; ---- binding a pattern. A walk sets the declared cells ("init") or stores through assignment
; targets ("put"); it builds no environment, so no walk result is one (a pcall's, here). A new
; binding's cells are made first, by a recursion over the pattern's names (jt2-pat-names, then jt-decl-set).

(define (jt2-bind p v env mode)
  (let ((tag (jt-tag p)))
    (cond ((= (kind p) "string") (jt2-bind-name p v env mode))
          ((= tag "Ident") (jt2-bind-name (get p 2) v env mode))
          ((= tag "Member") (jt2-put-member p v env))
          ((or (= tag "DefaultPat") (= tag "DefaultTarget")) (jt2-bind (get p 2) (jt2-default (get p 2) v (get p 3) env) env mode))
          ((or (= tag "ArrPat") (= tag "ArrTarget")) (jt2-bind-arr p v env mode))
          ((or (= tag "ObjPat") (= tag "ObjTarget")) (jt2-bind-obj p v env mode))
          (else nil))))

(define (jt2-bind-name name v env mode)
  (if (= mode "init") (jt-decl-set name v env) (jt-put-name name v env)))

; Environments of new bindings are built by recursion over the names; the code that runs in the
; bindings is called at the end of that recursion, so the cells are made where their code is.
(define (jt2-param-names ps i acc)
  (if (> i (len ps)) acc (jt2-param-names ps (+ i 1) (jt2-pat-names (get ps i) acc))))

; A catch parameter's cells, then its value bound in them and the catch body run.
(define (jt2-catch-cells ns p env err s ret brk cont last)
  (if (not ns)
      (do (jt2-bind p err env "init")
          (jt-block (get s 4) env ret brk cont last))
      (let ((n (get ns 1)))
        (let ((c (cell ES-UNDEF n #t)))
          (jt2-catch-cells (get ns 2) p (ic-extend env n c) err s ret brk cont last)))))

; The parameters' cells, then the arguments bound into them and the body run.
(define (jt2-params-cells ns ps i env args body)
  (if (not ns)
      (do (jt2-params-set ps i args env)
          (jt-body-run ps body env))
      (let ((n (get ns 1)))
        (let ((c (cell ES-UNDEF n #t)))
          (jt2-params-cells (get ns 2) ps i (ic-extend env n c) args body)))))

(define (jt2-const-mark n mode env)
  (if (= mode "const") (jt-mark (.. "%const:" n) #t env) env))

; Whether the parameters from index i on are all plain names (no pattern, default or rest): each is
; then a cell made holding its argument, with no earlier placeholder to set.
(define (jt2-simple-params? ps i)
  (cond ((> i (len ps)) #t)
        ((or (= (kind (get ps i)) "string") (= (jt-tag (get ps i)) "Ident")) (jt2-simple-params? ps (+ i 1)))
        (else #f)))

(define (jt2-simple-name p) (if (= (kind p) "string") p (get p 2)))

(define (jt2-simple-cells ps i env args body)
  (if (> i (len ps))
      (jt-body-run ps body env)
      (let ((n (jt2-simple-name (get ps i))))
        (let ((c (cell (es-arg args (- i 1)) n #t)))
          (jt2-simple-cells ps (+ i 1) (ic-extend env n c) args body)))))

; The parameters' values bound into their cells: a rest parameter takes the arguments from its index.
(define (jt2-params-set ps i args env)
  (if (> i (len ps))
      nil
      (let ((p (get ps i)) (idx (- i 1)))
        (do (if (= (jt-tag p) "Rest")
                (jt2-bind (get p 2) (es-arr-slice-from args idx (es-arr-len args)) env "init")
                (jt2-bind p (es-arg args idx) env "init"))
            (jt2-params-set ps (+ i 1) args env)))))

(define (jt2-loop-set left v env)
  (if (= (jt-tag left) "VarDecl")
      (jt2-bind (get (get (get left 3) 1) 2) v env "init")
      (jt2-bind left v env "put")))


; A default applies to an undefined value; an anonymous function takes the name it is bound to.
(define (jt2-default target v def env)
  (if (= v ES-UNDEF) (jt2-default-expr def env target) v))

(define (jt2-default-expr def env target)
  (if (= (kind target) "string")
      (jt-expr-named def env target)
      (if (= (jt-tag target) "Ident")
          (jt-expr-named def env (get target 2))
          (jt-expr def env))))

(define (jt2-name-of p)
  (cond ((= (kind p) "string") p)
        ((= (jt-tag p) "Ident") (get p 2))
        (else nil)))

(define (jt2-put-member p v env)
  (let ((obj (jt-expr (get p 2) env)))
    (let ((key (jt-prop-key (jt-member-key p env))))
      (es-obj-set-with obj key v (ic-has? env JT-STRICT)))))

(define (jt2-assign-pat ve target env)
  (let ((v (jt-expr ve env)))
    (do (jt2-bind target v env "put") v)))

; An array pattern: its iterator is stepped once per element (a hole too), its rest collects the
; remainder; an error while binding closes the iterator.
(define (jt2-bind-arr p v env mode)
  (let ((rec (jt2-iter-open v)))
    (let-values ((ok res) (pcall (fn () (jt2-arr-elems (get p 2) 1 (get p 3) rec env mode))))
      (if ok nil (do (jt2-iter-close-quiet rec) (fail res))))))

(define (jt2-arr-elems elems i rest rec env mode)
  (if (> i (len elems))
      (if rest
          (jt2-bind rest (jt2-iter-rest rec) env mode)
          (jt2-iter-close rec))
      (let ((el (get elems i)))
        (let ((item (jt2-iter-step rec)))
          (do (if el (jt2-bind el item env mode) nil)
              (jt2-arr-elems elems (+ i 1) rest rec env mode))))))

(define (jt2-bind-obj p v env mode)
  (if (es-nullish? v)
      (es-throw-type-error "Cannot destructure null or undefined")
      (jt2-obj-props (get p 2) 1 (get p 3) v env mode nil)))

; An object pattern's properties in order; its rest gets the own enumerable properties not yet named.
(define (jt2-obj-props props i rest obj env mode excluded)
  (if (> i (len props))
      (if rest (jt2-bind rest (jt2-obj-rest obj excluded) env mode) nil)
      (jt2-obj-prop props i rest obj env mode excluded (jt2-prop-key (get props i) env))))

(define (jt2-obj-prop props i rest obj env mode excluded key)
  (let ((p (get props i)))
    (do (jt2-bind (get p 3) (jt2-prop-value p obj key env) env mode)
        (jt2-obj-props props (+ i 1) rest obj env mode (list key excluded)))))

; Whether the key k is one of the names xs (a cons list of keys, dynamic).
(define (jt2-excluded? k xs)
  (cond ((not xs) #f)
        ((= (get xs 1) k) #t)
        (else (jt2-excluded? k (get xs 2)))))

(define (jt2-prop-key p env)
  (jt-prop-key (if (= (get p 4) 1) (jt-expr (get p 2) env) (get p 2))))

(define (jt2-prop-value p obj key env)
  (let ((v (es-obj-get obj key)))
    (if (get p 5) (jt-default v (get p 5) env) v)))

(define (jt2-obj-rest obj excluded)
  (let ((out (es-obj-new)) (src (jt2-to-obj obj)))
    (do (jt2-copy-props out src excluded (es-own-keys src #t #t)) out)))

(define (jt2-copy-props out o excluded ks)
  (let ((i (cell 0 "%cpi" #t)))
    (while (< (cell-get i) (es-arr-len ks))
      (js-tick)
      (let ((k (es-arg ks (cell-get i))))
        (cell-set! i (+ (cell-get i) 1))
        (if (not (jt2-excluded? k excluded))
            (let ((d (es-get-own-desc o k)))
              (if (and (not (= d nil)) (not (= (rawget d "enumerable") #f)))
                  (es-obj-set out k (es-obj-get o k))
                  nil))
            nil)))))

(define (jt2-to-obj v) (if (es-object-or-fn? v) v (es-to-object v)))

; ---- the iterator protocol over the runtime: a record {it, next, done}.

(define (jt2-iter-open val)
  (if (es-nullish? val)
      (es-throw-type-error "Cannot destructure null or undefined")
      (let ((it-fn (es-obj-get val (es-well-known-sym "iterator"))))
        (if (not (es-fn? it-fn))
            (es-throw-type-error "Value is not iterable")
            (let ((raw-it (es-fn-call it-fn val (es-arr-new))))
              (if (not (es-object-or-fn? raw-it))
                  (es-throw-type-error "Iterator result is not an object")
                  (let ((rec (table)))
                    (do (rawset rec "it" raw-it)
                        (rawset rec "next" (es-obj-get raw-it "next"))
                        (rawset rec "done" #f)
                        rec))))))))

(define (jt2-iter-step rec)
  (if (rawget rec "done")
      ES-UNDEF
      (let-values ((ok res) (pcall (fn () (es-fn-call (rawget rec "next") (rawget rec "it") (es-arr-new)))))
        (if (not ok) (do (rawset rec "done" #t) (fail res)))
        (if (not (es-object-or-fn? res))
            (do (rawset rec "done" #t) (es-throw-type-error "Iterator result is not an object"))
            (let-values ((ok2 v) (pcall (fn ()
                                   (if (es-to-bool (es-obj-get res "done"))
                                       (do (rawset rec "done" #t) ES-UNDEF)
                                       (es-obj-get res "value")))))
              (if ok2 v (do (rawset rec "done" #t) (fail v))))))))

(define (jt2-iter-close rec)
  (if (rawget rec "done")
      nil
      (let ((it (rawget rec "it")))
        (do (rawset rec "done" #t)
            (let ((ret-fn (es-obj-get it "return")))
              (if (es-nullish? ret-fn)
                  nil
                  (if (not (es-fn? ret-fn))
                      (es-throw-type-error "Iterator return is not callable")
                      (let ((rr (es-fn-call ret-fn it (es-arr-new))))
                        (if (es-object-or-fn? rr) nil (es-throw-type-error "Iterator result is not an object"))))))))))

(define (jt2-iter-close-quiet rec)
  (if (rawget rec "done") nil (pcall (fn () (jt2-iter-close rec)))))

(define (jt2-iter-rest rec)
  (let ((out (es-arr-new)))
    (do (while (not (rawget rec "done"))
          (js-tick)
          (let ((v (jt2-iter-step rec)))
            (if (rawget rec "done") nil (es-arr-push out v))))
        out)))

; ---- the binding of a for head's left side to the value v of one iteration: a declaration's
; pattern in the mode of its kind, or an assignment target.

(define (jt2-head-mode vk)
  (cond ((= vk "var") "init")
        ((= vk "const") "const")
        (else "cell")))

; One iteration of a for-in or for-of body: a let or const head's cells (by recursion over the names),
; then the head's value bound in them and the body run.
(define (jt2-iter-with s env v ret k lbls last)
  (let ((left (get s 2)))
    (if (and (= (jt-tag left) "VarDecl") (not (= (get left 2) "var")))
        (jt2-head-cells (jt2-pat-names (get (get (get left 3) 1) 2) nil) (jt2-head-mode (get left 2)) s env v ret k lbls last)
        (do (jt2-loop-set left v env)
            (jt-iter (get s 4) env ret k lbls last)))))

(define (jt2-head-cells ns mode s env v ret k lbls last)
  (if (not ns)
      (do (jt2-loop-set (get s 2) v env)
          (jt-iter (get s 4) env ret k lbls last))
      (let ((n (get ns 1)))
        (let ((c (cell ES-UNDEF n #t)))
          (jt2-head-cells (get ns 2) mode s (jt2-const-mark n mode (ic-extend env n c)) v ret k lbls last)))))

; ---- for-in: the enumerable string keys of the object and its prototypes, each checked as it comes
; up (a key deleted during the loop is skipped).

(define (jt2-forin s env ret lbls)
  (let ((obj (jt-expr (get s 3) env)))
    (if (es-nullish? obj)
        ES-UNDEF
        (let ((keys (es-arr-new)) (seen (table)))
          (do (jt2-forin-keys obj keys seen)
              (jt2-forin-loop s obj keys env ret lbls))))))

(define (jt2-forin-loop s obj keys env ret lbls)
  (let ((i (cell 0 "%fii" #t)) (lc (cell ES-UNDEF "%fil" #t)))
    (with-break (fn (k)
      (while (< (cell-get i) (es-arr-len keys))
        (js-tick)
        (let ((key (es-arg keys (cell-get i))))
          (cell-set! i (+ (cell-get i) 1))
          (if (jt2-has-key obj key)
              (cell-set! lc (jt2-iter-with s env key ret k lbls (cell-get lc)))
              nil)))
      (cell-get lc)))))

(define (jt2-has-key obj key)
  (if (es-object-or-fn? obj) (es-in key obj) #t))

(define (jt2-forin-keys obj out seen)
  (let ((cur (cell (jt2-to-obj obj) "%fkc" #t)))
    (while (not (= (cell-get cur) nil))
      (js-tick)
      (let ((o (cell-get cur)))
        (jt2-forin-add o out seen (es-own-keys o #f #t))
        (let ((p (es-get-proto o)))
          (cell-set! cur (if (and (es-object-or-fn? p) (not (= p o))) p nil)))))))

(define (jt2-forin-add o out seen ks)
  (let ((i (cell 0 "%fki" #t)))
    (while (< (cell-get i) (es-arr-len ks))
      (js-tick)
      (let ((k (es-arg ks (cell-get i))))
        (cell-set! i (+ (cell-get i) 1))
        (if (and (= (kind k) "string") (= (rawget seen k) nil))
            (let ((d (es-get-own-desc o k)))
              (do (rawset seen k #t)
                  (if (and (or (= d nil) (not (= (rawget d "enumerable") #f)))
                           (not (and (= k "__proto__") (= o (rawget ES-R "Object.prototype")))))
                      (es-arr-push out k)
                      nil)))
            nil)))))

; ---- for-of: the iterator is closed when the loop is left early (a break, a return, a labelled
; jump out, a throw); an error of the iterator itself leaves it done, so nothing is closed. The loop
; runs in a pcall thunk, and no escape may cross the thunk's function (mix): the thunk takes the
; outer escapes its body can take locally (as jt-try's thunk does, its frames), and the state st
; says, after the close, which of them the loop left by (jt-leave-st dispatches it outward).

(define (jt2-forof s env ret lbls)
  (let ((rec (jt2-iter-open (jt-expr (get s 3) env))) (st (cell "" "%st" #t)))
    (let-values ((ok res) (pcall (fn () (jt2-forof-thunk s rec env st ret lbls))))
      (if ok
          (do (jt2-iter-close rec) (jt-leave-st (jt2-outer-names (get s 4) env) st res env ret nil nil))
          (do (jt2-iter-close-quiet rec) (fail res))))))

; The thunk's own return escape is always there (its body's, or never thrown): the dispatch's
; return throws to the escape of the enclosing function, so no escape of the thunk is ever nil.
(define (jt2-forof-thunk s rec env st ret lbls)
  (with-return (fn (rl) (jt2-forof-tf (jt2-outer-names (get s 4) env) env st rl s rec lbls))))

; The frames of the outer escapes L (a cons list of names), then the loop; a frame the loop leaves by
; sets the state to its name, and a loop that completes sets it to "%nat".
(define (jt2-forof-tf L env st ret s rec lbls)
  (if (not L)
      (let ((c (jt2-forof-loop s rec env ret lbls)))
        (do (cell-set! st "%nat") c))
      (let ((name (get L 1)))
        (let ((w (with-break (fn (k) (jt2-forof-tf (get L 2) (jt-mark name k env) st ret s rec lbls)))))
          (do (if (= (cell-get st) "") (cell-set! st name) nil) w)))))

; The escapes of a loop body that leave the loop (jt-esc-bound: not its own break, continue and return).
(define (jt2-outer-names body env)
  (jt-esc-bound (jt-esc-names body nil) env #t))

(define (jt2-forof-loop s rec env ret lbls)
  (let ((lc (cell ES-UNDEF "%fol" #t)))
    (with-break (fn (k)
      (while (not (rawget rec "done"))
        (js-tick)
        (let ((v (jt2-iter-step rec)))
          (if (rawget rec "done")
              nil
              (cell-set! lc (jt2-iter-with s env v ret k lbls (cell-get lc))))))
      (cell-get lc)))))

; ---- with: the body runs in an object scope of the object (ToObject of the expression); its names
; that the object has resolve to its properties (jt-obj-scope).

(define (jt2-with s env ret brk cont last)
  (let ((o (jt2-to-obj (jt-expr (get s 2) env))))
    (let ((c (cell o JT-WITH #f)))
      (jt-stmt (get s 3) (jt-mark JT-WITH c env) ret brk cont last))))

; ---- direct eval: the source runs in the caller's scope (js2-dyn.qc runs it, on the names of the
; static chain, as the properties of an object scope); its var declarations go to the caller's
; variable object. A binding's accessors are closures over the caller's environment.

(define (jt2-direct-eval args env)
  (jt2-eval-run (es-arg args 0) (jt2-scope-obj env) (jt-vars-obj env) (ic-has? env JT-STRICT)))

(define (jt2-scope-obj env)
  (let ((o (es-obj-new)))
    (do (jt2-eval-define o (jt2-eval-names env nil) env) o)))

; The keys of the static chain (its names, and its markers, which no identifier can be), each once.
(define (jt2-eval-names env acc)
  (cond ((not env) acc)
        ((get env 5) (jt2-eval-names (get env 3) acc))
        (else (jt2-eval-names (get env 3) (jt-add (get env 1) acc)))))

(define (jt2-eval-define o ns env)
  (if (not ns)
      nil
      (let ((n (get ns 1)))
        (do (es-def-getter o n (jt2-accessor (es-fn-wrap-native (fn (this args) (jt-ident n env)) n 0)))
            (es-def-setter o n (jt2-accessor (es-fn-wrap-native (fn (this args) (jt-put-name n (es-arg args 0) env) ES-UNDEF) n 1)))
            (jt2-eval-define o (get ns 2) env)))))

; ---- object literals: accessors, spread properties, and the data properties of stage 1.

(define (jt2-prop o p env)
  (let ((tag (jt-tag p)) (pk (get p 5)))
    (cond ((= tag "SpreadProp") (jt2-copy-spread o (jt-expr (get p 2) env)))
          ((= pk "get") (let ((key (jt2-prop-key p env))) (es-def-getter o key (jt2-accessor (jt-expr (get p 3) env)))))
          ((= pk "set") (let ((key (jt2-prop-key p env))) (es-def-setter o key (jt2-accessor (jt-expr (get p 3) env)))))
          (else (jt2-init-prop o p env)))))

; An accessor is not a constructor and has no prototype.
(define (jt2-accessor f)
  (do (rawset f ES-IS-CTOR #f)
      (rawset f "prototype" nil)
      (let ((mds (es-get-descs f)))
        (if (es-tbl? mds) (rawset mds "prototype" nil) nil))
      f))

(define (jt2-init-prop o p env)
  (let ((key (jt2-prop-key p env)))
    (let ((v (if (= (get p 4) 1) (jt-expr (get p 3) env) (jt-expr-named (get p 3) env (get p 2)))))
      (if (and (= (get p 4) 0) (= key "__proto__"))
          (es-obj-set o key v)
          (es-def-enum o key v)))))

(define (jt2-copy-spread o src)
  (if (es-nullish? src)
      nil
      (let ((s (jt2-to-obj src)))
        (jt2-copy-props o s nil (es-own-keys s #t #t)))))

; ---- optional chaining: a Chain's short-circuit escape carries undefined out of the chain.

(define (jt2-chain e env)
  (with-break (fn (ck)
    (let ((c (cell ck JT2-CHAIN #t)))
      (jt-expr (get e 2) (jt-mark JT2-CHAIN c env))))))

(define (jt2-short env)
  (throw (cell-get (ic-lookup env JT2-CHAIN)) ES-UNDEF))

(define (jt2-opt-short e obj env)
  (if (and (= (get e 5) 1) (es-nullish? obj)) (jt2-short env) nil))

(define (jt2-call-with f this e env)
  (do (if (and (= (get e 4) 1) (es-nullish? f)) (jt2-short env) nil)
      (let ((as (get e 3)))
        (let ((n (len as)))
          (cond ((= n 0) (es-fn-call f this (es-args-0)))
                ((and (= n 1) (not (= (jt-tag (get as 1)) "Spread")))
                 (es-fn-call f this (es-args-1 (jt-expr (get as 1) env))))
                ((and (= n 2) (not (= (jt-tag (get as 1)) "Spread")) (not (= (jt-tag (get as 2)) "Spread")))
                 (es-fn-call f this (es-args-2 (jt-expr (get as 1) env) (jt-expr (get as 2) env))))
                (else (es-fn-call f this (jt-args as 1 env (es-arr-new)))))))))

; ---- switch: the discriminant, then the first case whose test is strictly equal (the default
; when none is), then the statements of that case and every case after it. One lexical scope
; holds all the cases' declarations; a case's own statements run in it.

(define (jt2-switch s env ret brk cont)
  (let ((disc (jt-expr (get s 2) env)))
    (jt2-case-cells (get s 3) 1 1 env disc ret cont)))

; The lexical names of the cases' statements, one scope: case i, statement j, then the rest.
(define (jt2-case-cells cases i j env disc ret cont)
  (if (> i (len cases))
      (do (jt2-case-fns cases 1 env)
          (jt2-switch-run disc cases env ret cont))
      (let ((stmts (get (get cases i) 3)))
        (if (> j (len stmts))
            (jt2-case-cells cases (+ i 1) 1 env disc ret cont)
            (jt2-stmt-cells (get stmts j) cases i j env disc ret cont)))))

(define (jt2-stmt-cells s cases i j env disc ret cont)
  (let ((tag (jt-tag s)))
    (cond ((and (= tag "VarDecl") (not (= (get s 2) "var")))
           (jt2-lex-cells (jt-decl-names (get s 3) 1 nil) (get s 2) cases i j env disc ret cont))
          ((= tag "FuncDecl")
           (let ((c (cell ES-UNDEF (get s 2) #t)))
             (jt2-case-cells cases i (+ j 1) (ic-extend env (get s 2) c) disc ret cont)))
          (else (jt2-case-cells cases i (+ j 1) env disc ret cont)))))

(define (jt2-lex-cells ns vk cases i j env disc ret cont)
  (if (not ns)
      (jt2-case-cells cases i (+ j 1) env disc ret cont)
      (let ((n (get ns 1)))
        (let ((c (cell JT-TDZ n #t)))
          (jt2-lex-cells (get ns 2) vk cases i j (jt-lex-marks n vk (ic-extend env n c)) disc ret cont)))))

(define (jt2-case-fns cases i env)
  (if (> i (len cases))
      nil
      (do (jt-scope-fns (get (get cases i) 3) 1 env #f)
          (jt2-case-fns cases (+ i 1) env))))

(define (jt2-switch-run disc cases senv ret cont)
  (let ((m (jt2-case-find disc cases 1 senv (jt2-default-index cases 1))))
    (if (> m 0)
        (with-break (fn (k) (jt2-case-run cases 1 m senv ret k cont ES-UNDEF)))
        ES-UNDEF)))

(define (jt2-default-index cases i)
  (if (> i (len cases))
      0
      (if (get (get cases i) 2) (jt2-default-index cases (+ i 1)) i)))

; The index of the case that runs: the first whose test is strictly equal to the discriminant (the tests
; are evaluated in order, only until one is hit), else the default's index.
(define (jt2-case-find disc cases i senv dflt)
  (if (> i (len cases))
      dflt
      (if (and (get (get cases i) 2) (es-strict-eq disc (jt-expr (get (get cases i) 2) senv)))
          i
          (jt2-case-find disc cases (+ i 1) senv dflt))))

; The statements of the cases from index m on, in order, the completion value threaded through.
(define (jt2-case-run cases i m senv ret brk cont last)
  (if (> i (len cases))
      last
      (jt2-case-run cases (+ i 1) m senv ret brk cont
        (if (>= i m) (jt-stmts (get (get cases i) 3) 1 senv ret brk cont last) last))))

; ---- new.target: a non-arrow function takes the constructor that `new` set (and clears the
; stack); it binds that value when its body, or its parameters, use new.target.

(define JT2-NT "%js2-nt")
(define JT2-CHAIN "%js2-chain")

(define (jt2-regexp e) (es-regexp-new (get e 2) (get e 3)))
