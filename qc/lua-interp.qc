;; legacy: mutates
; lua-interp.qc: Lua's definition, an interpreter of the Lua AST (src/tree.rs: a node is
; {tag, line, kids...}) in mix's subject language, over interp-core.qc (loaded first), which it
; shares with QuenchCode. Its entry, (li-run chunk), runs a chunk. Specialized to a chunk it is
; the chunk in QuenchCode (the first projection), one VM operation per Lua operation; mix
; specialized to it is the Lua compiler (the second).
;
; What Lua adds to the core: statements and blocks (a local scopes over the rest of its block),
; return and break as escapes, the numeric and generic for, method calls, multiple values (a
; call, method call or `...` last in a list passes all its values), its operator names and
; table constructors. Its values and operations are the VM's own, so metamethods, coercions and
; int/float arithmetic come with them.
;
; A block runs as (li-block b i env ret brk until): its statements from b[i], `ret` the escape of
; the enclosing function, `brk` of the innermost loop, `until` repeat's test, checked at the end
; in the block's scope, or FN-END for a function's body, which returns no values at its end.

(define STRUCTURAL '("li-ev" "li-block" "li-statement" "li-region" "li-label" "li-stat" "li-local" "li-effects" "li-if" "li-assign"
                     "li-store" "li-table" "li-fields" "li-items" "li-op" "li-end" "li-return"
                     "ic-ev" "ic-body" "li-const" "li-ev-at" "li-step" "li-func" "li-call"
                     "li-local-values" "li-assign-values" "li-forin" "li-forin-body" "li-list" "li-paren" "li-params"
                     "li-chk-chunk" "li-chk-stats" "li-chk-stat" "li-chk-if" "li-chk-exp" "li-chk-kids" "li-chk-val" "li-chk-func" "li-chk-targets" "li-chk-target"
                     "li-chk-close" "li-chk-label" "li-chk-goto" "li-chk-err" "li-label-at" "li-earlier-label" "li-earlier-in" "li-back-label?" "li-fwd-label"
                     "li-jump-scope" "li-local-between" "li-only-labels?" "li-sc-names" "li-sc-bind" "li-sc-stat" "li-sc-block" "li-const-name?"))

; Binding-time declarations (checked by mix-bta.qc, never enforced; the same convention as
; js-interp.qc's BT-SIGS): S = must be static (AST, scope and environment shape, indices, flags,
; names), D = may be dynamic (a run-time value: a result, an escape, a continuation, a cell, a
; callee or an iterator's state).
(define BT-SIGS
  '(
  ("li-ev" S S)
  ("li-block" S S S D D S)
  ("li-statement" S S S D D S)
  ("li-region" S S S S D D S)
  ("li-label" S S S D D S)
  ("li-stat" S S D D)
  ("li-local" S S S S S S D D S)
  ("li-effects" S S S)
  ("li-if" S S S D D)
  ("li-assign" S S S S)
  ("li-store" S D S)
  ("li-table" S S)
  ("li-fields" D S S S)
  ("li-items" D S S S)
  ("li-op" S S S)
  ("li-end" S S D D)
  ("li-return" S S D)
  ("ic-ev" S S)
  ("ic-body" D S)
  ("li-const" S S S)
  ("li-ev-at" S S S)
  ("li-step" S S)
  ("li-func" S S)
  ("li-call" D S S)
  ("li-local-values" S S S S S S D D S)
  ("li-assign-values" S S S S)
  ("li-forin" S S D D)
  ("li-forin-body" S D D D S D D)
  ("li-list" S S)
  ("li-paren" S S)
  ("li-params" S S S)
  ("li-chk-chunk" S)
  ("li-chk-stats" S S S S S S)
  ("li-chk-stat" S S S S S S S)
  ("li-chk-if" S S S S S)
  ("li-chk-exp" S S)
  ("li-chk-kids" S S S)
  ("li-chk-val" D S)
  ("li-chk-func" S S)
  ("li-chk-targets" S S S)
  ("li-chk-target" S S)
  ("li-chk-close" S S S)
  ("li-chk-label" S S S S)
  ("li-chk-goto" S S)
  ("li-chk-err" S S)
  ("li-label-at" S S S S)
  ("li-earlier-label" S S S S)
  ("li-earlier-in" S S)
  ("li-back-label?" S S)
  ("li-fwd-label" S S)
  ("li-jump-scope" D S S S)
  ("li-local-between" S S S)
  ("li-only-labels?" S S)
  ("li-sc-names" S S S)
  ("li-sc-bind" S S S)
  ("li-sc-stat" S S)
  ("li-sc-block" S S S)
  ("li-const-name?" S S)))

(define (ic-ev e env) (li-ev e env))
(define (ic-body f env) (with-return (fn (ret) (li-block (ast-func-block f) KIDS env ret nil FN-END))))

; The kids of a node start after its tag and line.
(define KIDS 3)

; ---- the records: the tree's nodes and the static pass's and runtime's small structures, each
; a list whose fields sit at fixed positions. A node is (tag line kid...), its kids from KIDS on
; in the order the parser builds them (src/lua/mod.rs lists each shape: that file is the layout's
; producer). Each accessor names one position; each is one `get` at a constant index, which mix
; folds where the record is static. A list's items (the kids of a block, the names of a local) are
; walked by index, which is not a field.

(define (ast-tag n) (get n 1))
(define (ast-line n) (get n 2))

; chunk {chunk, line, block, name, assigned names, has a goto, declared names}
(define (ast-chunk-block c) (get c 3))
(define (ast-chunk-name c) (get c 4))
(define (ast-chunk-assigned c) (get c 5))
(define (ast-chunk-goto c) (get c 6))
(define (ast-chunk-declared c) (get c 7))

; statements
(define (ast-local-names s) (get s 3))
(define (ast-local-exprs s) (get s 4))
(define (ast-localfunc-name s) (get s 3))
(define (ast-localfunc-func s) (get s 4))
(define (ast-return-exprs s) (get s 3))
(define (ast-label-name s) (get s 3))
(define (ast-goto-name s) (get s 3))
(define (ast-assign-targets s) (get s 3))
(define (ast-assign-exprs s) (get s 4))
(define (ast-callstat-call s) (get s 3))
(define (ast-while-cond s) (get s 3))
(define (ast-while-block s) (get s 4))
(define (ast-repeat-block s) (get s 3))
(define (ast-repeat-cond s) (get s 4))
(define (ast-fornum-name s) (get s 3))
(define (ast-fornum-start s) (get s 4))
(define (ast-fornum-limit s) (get s 5))
(define (ast-fornum-step s) (get s 6))
(define (ast-fornum-block s) (get s 7))
(define (ast-forin-names s) (get s 3))
(define (ast-forin-exprs s) (get s 4))
(define (ast-forin-block s) (get s 5))
(define (ast-function-target s) (get s 3))
(define (ast-function-func s) (get s 4))
(define (ast-do-block s) (get s 3))

; expressions
(define (ast-const-value e) (get e 3))
(define (ast-name-id e) (get e 3))
(define (ast-func-names e) (get e 3))
(define (ast-func-vararg e) (get e 4))
(define (ast-func-block e) (get e 5))
(define (ast-index-obj e) (get e 3))
(define (ast-index-key e) (get e 4))
(define (ast-call-fn e) (get e 3))
(define (ast-call-exprs e) (get e 4))
(define (ast-method-obj e) (get e 3))
(define (ast-method-name e) (get e 4))
(define (ast-method-exprs e) (get e 5))
(define (ast-left e) (get e 3))
(define (ast-right e) (get e 4))
(define (ast-operand e) (get e 3))
(define (ast-table-items e) (get e 3))
(define (ast-table-fields e) (get e 4))
(define (ast-field-key f) (get f 3))
(define (ast-field-value f) (get f 4))

; attributed name {attrib, line, name, attribute}
(define (ast-attrib-name a) (get a 3))
(define (ast-attrib-kind a) (get a 4))

; a static scope (sc-name, sc-const, sc-outer): the names in scope, innermost first.
(define (sc-name sc) (get sc 1))
(define (sc-const sc) (get sc 2))
(define (sc-outer sc) (get sc 3))
; a frame (frame-block, frame-at, frame-repeat) of a chain of frames (chain-frame, chain-outer).
(define (frame-block f) (get f 1))
(define (frame-at f) (get f 2))
(define (frame-repeat f) (get f 3))
(define (chain-frame c) (get c 1))
(define (chain-outer c) (get c 2))
; a label found in a chain: its frame and the position of the label in the frame's block.
(define (hit-frame h) (get h 1))
(define (hit-at h) (get h 2))
; a compile-time error (err-line, err-msg).
(define (err-line e) (get e 1))
(define (err-msg e) (get e 2))
; a runtime label entry (label-escape, label-block): the escape of the region or loop, the block.
(define (label-escape l) (get l 1))
(define (label-block l) (get l 2))
; a cons of a name list (cons-head, cons-tail).
(define (cons-head l) (get l 1))
(define (cons-tail l) (get l 2))

(define (li-var x env) (if (get (li-fact env FACT-LOCALS) x) (ic-var x env) (global-get x)))
(define (li-set x v env) (if (get (li-fact env FACT-LOCALS) x) (ic-set x v env) (global-set! x v)))
(define (li-fact env k) (get (ic-facts env) k))
; The environment's root entry: the chunk's facts (FACT-MUTS FACT-GOTOS FACT-CHUNK FACT-LOCALS),
; which every entry carries (ic-extend), so finding them walks nothing. Lua names never contain
; "%", so no local shadows it.
(define FACTS "%facts")
; The chunk's assigned names (a static set, name -> #t), whether it has a goto, and its name, the
; prefix of compile-time errors.
(define FACT-MUTS 1)
(define FACT-GOTOS 2)
(define FACT-CHUNK 3)
; The names the chunk declares anywhere (a static set, name -> #t): a name outside it is a global
; wherever it is read or assigned, found with no walk of the environment.
(define FACT-LOCALS 4)
; The `until` of a function's body: its end returns no values.
(define FN-END #t)

; ---- blocks and statements ----

(define (li-block b i env ret brk until)
  (if (> i (len b))
      (li-end until env ret brk)
      (let ((p (li-forward b i env)))
        (if p
            (li-region b i p env ret brk until)
            (li-statement b i env ret brk until)))))

(define (li-statement b i env ret brk until)
      (let ((s (get b i)) (tag (ast-tag (get b i))))
        (cond ((= tag "local") (li-local s KIDS b i env env ret brk until))
              ((= tag "localfunc")
               (let ((c (cell nil (ast-localfunc-name s))))
                 (let ((inner (ic-extend env (ast-localfunc-name s) c)))
                   (cell-set! c (li-func (ast-localfunc-func s) inner))
                   (li-block b (+ i 1) inner ret brk until))))
              ((= tag "return") (at (ast-line s) (li-return (ast-return-exprs s) env ret)))
              ((= tag "label") (li-label b i env ret brk until))
              (else (at (ast-line s) (li-stat s env ret brk)) (li-block b (+ i 1) env ret brk until)))))

; The end of a block: nil, for repeat's body its test, for a function's body no values.
(define (li-end until env ret brk)
  (cond ((= until FN-END) (call* throw ret))
        (until (if (li-ev until env) (throw brk nil)))
        (else nil)))

; local names = exprs: each name a cell of its expression, evaluated in the scope before them.
(define (li-local s j b i env inner ret brk until)
  (let ((names (ast-local-names s)) (exprs (ast-local-exprs s)))
    (cond ((> j (len names)) (li-effects exprs j env) (li-block b (+ i 1) inner ret brk until))
          ((and (= j (len exprs)) (< j (len names)) (li-multi? exprs))
           (li-local-values s j b i env inner ret brk until))
          (else (let ((name (li-name (get names j))))
                  (let ((c (cell (at (ast-line s) (li-ev-at exprs j env)) name (ic-mut? name env))))
                    (li-local s (+ j 1) b i env (ic-extend inner name c) ret brk until)))))))

; Whether the last of a list of expressions passes all its values.
(define MULTI (tag-set '("call" "method" "vararg")))
(define (li-multi? es) (and (>= (len es) KIDS) (get MULTI (ast-tag (get es (len es))))))

; The names from j on bound to the values of the last expression.
(define (li-local-values s j b i env inner ret brk until)
  (let ((ns (ast-local-names s)) (e (get (ast-local-exprs s) j)))
    (let ((params (li-params ns j env)))
      (values-cells params (fn () (li-ev e env))
        (fn (cs) (li-block b (+ i 1) (ic-bind params cs 1 inner) ret brk until))))))

; The names ns[j..] as the static list (name mut rest).
(define (li-params ns j env)
  (if (> j (len ns)) nil
      (let ((name (li-name (get ns j))))
        (list name (ic-mut? name env) (li-params ns (+ j 1) env)))))

; A name, or an attributed name {attrib, line, name, attribute}.
(define (li-name x) (if (= (kind x) "string") x (ast-attrib-name x)))

(define (li-ev-at es j env) (if (<= j (len es)) (li-ev (get es j) env) nil))

; Expressions past the names: evaluated for their effects.
(define (li-effects es j env)
  (if (<= j (len es)) (do (li-ev (get es j) env) (li-effects es (+ j 1) env))))

; return exprs: one value, or all of them, the last passing all its values.
(define (li-return es env ret)
  (let ((n (- (len es) (- KIDS 1))))
    (cond ((= n 0) (call* throw ret))
          ((and (= n 1) (not (li-multi? es))) (throw ret (li-ev (get es KIDS) env)))
          (else (call* throw ret (ic-vals* es KIDS env))))))

(define (li-stat s env ret brk)
  (let ((tag (ast-tag s)))
    (cond ((= tag "callstat") (li-ev (ast-callstat-call s) env) nil)
          ((= tag "assign") (li-assign (ast-assign-targets s) (ast-assign-exprs s) KIDS env))
          ((= tag "if") (li-if s KIDS env ret brk))
          ((= tag "while")
           (with-break (fn (k) (while (li-ev (ast-while-cond s) env) (li-block (ast-while-block s) KIDS env ret k nil)))))
          ((= tag "repeat")
           (with-break (fn (k) (while #t (li-block (ast-repeat-block s) KIDS env ret k (ast-repeat-cond s))))))
          ((= tag "fornum")
           (with-break (fn (k) (for (x (li-ev (ast-fornum-start s) env) (li-ev (ast-fornum-limit s) env) (li-step s env))
                                 (let ((c (cell x (ast-fornum-name s) (ic-mut? (ast-fornum-name s) env)))) (li-block (ast-fornum-block s) KIDS (ic-extend env (ast-fornum-name s) c) ret k nil))))))
          ((= tag "function") (li-store (ast-function-target s) (li-ev (ast-function-func s) env) env))
          ((= tag "forin") (with-break (fn (k) (li-forin s env ret k))))
          ((= tag "break") (if brk (throw brk nil) (fail "lua-interp: a break outside a loop, which the static check refuses")))
          ((= tag "goto") (li-goto s env))
          ((= tag "do") (li-block (ast-do-block s) KIDS env ret brk nil))
          (else (fail (.. "lua-interp: no statement " tag))))))

(define (li-step s env) (if (ast-fornum-step s) (li-ev (ast-fornum-step s) env) 1))

; Pairs of test and body from s[j], and an odd last body, the else.
(define (li-if s j env ret brk)
  (cond ((> j (len s)) nil)
        ((= j (len s)) (li-block (get s j) KIDS env ret brk nil))
        (else (if (li-ev (get s j) env)
                  (li-block (get s (+ j 1)) KIDS env ret brk nil)
                  (li-if s (+ j 2) env ret brk)))))

; targets = exprs: every expression evaluated, then the targets stored right to left.
(define (li-assign ts es j env)
  (cond ((> j (len ts)) (li-effects es j env))
        ((and (= j (len es)) (< j (len ts)) (li-multi? es)) (li-assign-values ts (get es j) j env))
        ((= (len ts) KIDS) (li-store (get ts j) (li-ev-at es j env) env) (li-effects es (+ j 1) env))
        (else (let ((v (li-ev-at es j env)))
                (li-assign ts es (+ j 1) env)
                (li-store (get ts j) v env)))))

; The targets from j on set to the values of e (2 or 3 of them), right to left.
(define (li-assign-values ts e j env)
  (let ((m (- (len ts) (- j 1))))
    (cond ((= m 2) (let-values ((x1 x2) (li-ev e env))
                     (li-store (get ts (+ j 1)) x2 env)
                     (li-store (get ts j) x1 env)))
          ((= m 3) (let-values ((x1 x2 x3) (li-ev e env))
                     (li-store (get ts (+ j 2)) x3 env)
                     (li-store (get ts (+ j 1)) x2 env)
                     (li-store (get ts j) x1 env)))
          (else (fail "lua-interp: an assignment of more than three values from one expression")))))

; for names in exprs: the iterator triple, from one expression's values or up to three.
(define (li-forin s env ret k)
  (let ((es (ast-forin-exprs s)))
    (if (= (len es) KIDS)
        (let-values ((f st ctl) (li-ev (get es KIDS) env)) (li-forin-body s f st ctl env ret k))
        (li-forin-body s (li-ev-at es 3 env) (li-ev-at es 4 env) (li-ev-at es 5 env) env ret k))))

(define (li-forin-body s f st ctl env ret k)
  (let ((params (li-params (ast-forin-names s) KIDS env)))
    (forin-cells params f st ctl
      (fn (cs) (li-block (ast-forin-block s) KIDS (ic-bind params cs 1 env) ret k nil)))))

(define (li-store t v env)
  (if (= (ast-tag t) "name")
      (li-set (ast-name-id t) v env)
      (put! (li-ev (ast-index-obj t) env) (li-ev (ast-index-key t) env) v)))

; ---- expressions ----

(define (li-ev e env)
  (let ((tag (ast-tag e)))
    (cond ((= tag "name") (li-var (ast-name-id e) env))
          ((= tag "index") (get (li-ev (ast-index-obj e) env) (li-ev (ast-index-key e) env)))
          ((= tag "call") (li-call (li-ev (ast-call-fn e) env) (ast-call-exprs e) env))
          ((= tag "method") (ic-method (li-ev (ast-method-obj e) env) (ast-method-name e) (ast-method-exprs e) KIDS env))
          ((= tag "and") (and (li-ev (ast-left e) env) (li-ev (ast-right e) env)))
          ((= tag "or") (or (li-ev (ast-left e) env) (li-ev (ast-right e) env)))
          ((= tag "func") (li-func e env))
          ((= tag "vararg") (let ((va (ic-lookup env "..."))) (va-all va)))
          ((= tag "table") (li-table e env))
          ((= tag "paren") (li-paren (ast-operand e) env))
          (else (li-const e tag env)))))

; (e): one value of e. A let keeps one value of a call; any other expression has one.
(define (li-paren e env)
  (if (get MULTI (ast-tag e)) (let ((v (li-ev e env))) v) (li-ev e env)))

(define (li-call f es env) (if (li-multi? es) (ic-call* f es KIDS env) (ic-call f es KIDS env)))

; A func node {func, line, names, vararg, block, name}.
(define (li-func e env) (if (ast-func-vararg e) (ic-fn-va (ast-func-names e) KIDS e env) (ic-fn (ast-func-names e) KIDS e env)))

(define (li-const e tag env)
  (cond ((= tag "nil") nil)
        ((= tag "true") #t)
        ((= tag "false") #f)
        ((or (= tag "int") (= tag "float") (= tag "str")) (ast-const-value e))
        (else (li-op e tag env))))

; Operators: Lua's names for the VM's operations.
(define (li-op e tag env)
  (cond ((= tag "neg") (ic-prim1 "-" (li-ev (ast-operand e) env)))
        ((= tag "not") (not (li-ev (ast-operand e) env)))
        ((= tag "len") (ic-prim1 "len" (li-ev (ast-operand e) env)))
        ((= tag "bnot") (ic-prim1 "~" (li-ev (ast-operand e) env)))
        ((= tag "==") (= (li-ev (ast-left e) env) (li-ev (ast-right e) env)))
        ((= tag "~=") (not (= (li-ev (ast-left e) env) (li-ev (ast-right e) env))))
        (else (ic-prim2 tag (li-ev (ast-left e) env) (li-ev (ast-right e) env)))))

; {items..., fields...}: a new table, items at 1, 2, ..., then each field.
(define (li-table e env)
  (if (li-multi? (ast-table-items e))
      (let ((t (li-list (ast-table-items e) env)))
        (li-fields t (ast-table-fields e) KIDS env)
        t)
      (let ((t (table)))
        (li-items t (ast-table-items e) KIDS env)
        (li-fields t (ast-table-fields e) KIDS env)
        t)))

; Items whose last passes all its values: one list*.
(define (li-list items env) (call* list%of (ic-vals* items KIDS env)))

(define (li-items t items j env)
  (if (<= j (len items))
      (do (put! t (- j (- KIDS 1)) (li-ev (get items j) env))
          (li-items t items (+ j 1) env))))

(define (li-fields t fields j env)
  (if (<= j (len fields))
      (let ((f (get fields j)))
        (put! t (li-ev (ast-field-key f) env) (li-ev (ast-field-value f) env))
        (li-fields t fields (+ j 1) env))))

; ---- goto: a jump region ending at its label, a loop starting at it ----
;
; A label L is bound in the environment under "::L" to (escape block): a forward goto leaves the
; region from the first statement that names L up to L, which the block runs as a with-goto; a
; backward one restarts the loop the block's rest after L runs in. Labels exist only in chunks
; with a goto (FACT-GOTOS, which the parser finds).

(define (li-label-key name) (.. "::" name))

; The index of the furthest label after b[i] that b[i] jumps to and no region opened yet.
(define (li-forward b i env)
  (and (li-fact env FACT-GOTOS) (not (= (ast-tag (get b i)) "label"))
       (li-furthest b (+ i 1) (li-gotos (get b i) nil) env #f)))

(define (li-furthest b j targets env best)
  (cond ((> j (len b)) best)
        ((and (= (ast-tag (get b j)) "label") (li-member? (ast-label-name (get b j)) targets)
              (not (ic-lookup env (li-label-key (ast-label-name (get b j))))))
         (li-furthest b (+ j 1) targets env j))
        (else (li-furthest b (+ j 1) targets env best))))

; b[i..p) as a region a goto to the label b[p] leaves, then the block from the label on.
(define (li-region b i p env ret brk until)
  (with-goto (fn (k) (li-block b i (ic-extend env (li-label-key (ast-label-name (get b p))) (list k b)) ret brk nil)))
  (li-block b p env ret brk until))

; At a label: the end of its region when one is open, a loop when a later statement jumps back.
(define (li-label b i env ret brk until)
  (let ((name (ast-label-name (get b i))))
    (cond ((let ((open (ic-lookup env (li-label-key name)))) (and open (= (label-block open) b))) nil)
          ((li-jumps-back? b (+ i 1) name)
           (with-break (fn (out)
             (while #t
               (with-goto (fn (again)
                 (li-block b (+ i 1) (ic-extend env (li-label-key name) (list again nil)) ret brk until)
                 (throw out nil)))))))
          (else (li-block b (+ i 1) env ret brk until)))))

(define (li-jumps-back? b j name)
  (and (<= j (len b)) (or (li-member? name (li-gotos (get b j) nil)) (li-jumps-back? b (+ j 1) name))))

; The labels the gotos in tree t name, added to acc.
(define (li-gotos t acc)
  (if (= (kind t) "table")
      (let ((a (li-gotos-from t 1 (if (= (ast-tag t) "goto") (list (ast-goto-name t) acc) acc))))
        (if (= (ast-tag t) "fornum") (li-gotos (ast-fornum-block t) a) a))
      acc))

(define (li-gotos-from t i acc) (if (> i (len t)) acc (li-gotos-from t (+ i 1) (li-gotos (get t i) acc))))

; ---- assigned names: a local no assignment names is immutable, so its facts outlive every use ----

(define (ic-mut? name env) (= (get (li-fact env FACT-MUTS) name) #t))

(define (li-member? name names)
  (cond ((not names) #f)
        ((= (cons-head names) name) #t)
        (else (li-member? name (cons-tail names)))))

; The chunk's assigned names (the parser lists them) as a set.
(define (li-names-set names i acc) (if (> i (len names)) acc (li-names-set names (+ i 1) (assoc acc (get names i) #t))))

; A chunk {chunk, line, block, name, assigned names, has a goto, declared names}: its block, run as the main
; function's body. Lua's compile-time errors come first: the static pass checks the whole chunk, and a
; refused chunk is the refusal alone, `(fail "name:line: message")` (the loader reports it at load).
(define (li-run chunk)
  (let ((bad (li-chk-chunk chunk)))
    (if bad
        (fail (.. (ast-chunk-name chunk) ":" (err-line bad) ": " (err-msg bad)))
        (with-return (fn (ret)
          (li-block (ast-chunk-block chunk) KIDS (list FACTS #f #f (list (li-names-set (ast-chunk-assigned chunk) KIDS (list)) (ast-chunk-goto chunk) (ast-chunk-name chunk) (li-names-set (ast-chunk-declared chunk) KIDS (list)))) ret nil FN-END))))))

; ---- compile-time errors: Lua's, found by one static pass over the whole chunk before it runs
; (li-chk-stats), so an error is raised at load, whether or not the code runs. A check returns the
; first error in source order as {line, message}, or nil; `or` passes the first one up.
;
; The scope sc holds const names and their shadows, innermost first: {name, const, outer}. The chain is the
; blocks around the code checked, innermost first: each {block, j, repeat body, outer}, j the
; statement of that block that holds the code. A label of such a block before j is visible to a
; goto backward, one after j forward. inloop says a loop of the function encloses the code.

(define (li-chk-err line msg) (list line msg))

; The first error of the chunk's block, or nil.
(define (li-chk-chunk chunk) (li-chk-stats (ast-chunk-block chunk) KIDS nil nil #f #f))

; The statements of block b from b[i] on, checked in the scope sc.
(define (li-chk-stats b i sc chain inloop rep)
  (if (> i (len b)) nil
      (let ((s (get b i)))
        (or (li-chk-stat s b i sc chain inloop rep)
            (li-chk-stats b (+ i 1) (li-sc-stat s sc) chain inloop rep)))))

(define (li-chk-stat s b i sc chain inloop rep)
  (let ((tag (ast-tag s)))
    (cond ((= tag "callstat") (li-chk-exp (ast-callstat-call s) sc))
          ((= tag "assign") (or (li-chk-targets (ast-assign-targets s) KIDS sc) (li-chk-kids s KIDS sc)))
          ((= tag "local") (or (li-chk-kids s KIDS sc) (li-chk-close (ast-local-names s) KIDS (ast-line s))))
          ((= tag "if") (li-chk-if s KIDS sc (li-here b i rep chain) inloop))
          ((= tag "return") (li-chk-kids s KIDS sc))
          ((= tag "localfunc") (li-chk-func (ast-localfunc-func s) (li-sc-stat s sc)))
          ((= tag "function") (or (li-chk-target (ast-function-target s) sc) (li-chk-exp (ast-function-func s) sc)))
          ((= tag "while") (or (li-chk-exp (ast-while-cond s) sc) (li-chk-stats (ast-while-block s) KIDS sc (li-here b i rep chain) #t #f)))
          ((= tag "repeat")
           (or (li-chk-stats (ast-repeat-block s) KIDS sc (li-here b i rep chain) #t #t) (li-chk-exp (ast-repeat-cond s) (li-sc-block (ast-repeat-block s) KIDS sc))))
          ((= tag "fornum")
           (or (li-chk-val (ast-fornum-start s) sc) (li-chk-val (ast-fornum-limit s) sc) (li-chk-val (ast-fornum-step s) sc)
               (li-chk-stats (ast-fornum-block s) KIDS (li-sc-bind (ast-fornum-name s) #f sc) (li-here b i rep chain) #t #f)))
          ((= tag "forin")
           (or (li-chk-exp (ast-forin-exprs s) sc) (li-chk-stats (ast-forin-block s) KIDS (li-sc-names (ast-forin-names s) KIDS sc) (li-here b i rep chain) #t #f)))
          ((= tag "do") (li-chk-stats (ast-do-block s) KIDS sc (li-here b i rep chain) inloop #f))
          ((= tag "break") (if inloop nil (li-chk-err (ast-line s) (.. "break outside loop at line " (ast-line s)))))
          ((= tag "goto") (li-chk-goto s (li-here b i rep chain)))
          ((= tag "label") (li-chk-label s b i chain))
          (else nil))))

; The frame of the statement b[i] (with its block's repeat-body flag) on the chain of its blocks.
(define (li-here b i rep chain) (list (list b i rep) chain))

; An if's tests and blocks from s[j]; an odd last block is the else.
(define (li-chk-if s j sc here inloop)
  (cond ((> j (len s)) nil)
        ((= j (len s)) (li-chk-stats (get s j) KIDS sc here inloop #f))
        (else (or (li-chk-exp (get s j) sc)
                  (li-chk-stats (get s (+ j 1)) KIDS sc here inloop #f)
                  (li-chk-if s (+ j 2) sc here inloop)))))

; Expressions: a function body is checked in its own chain (no labels or loops of the enclosing
; code are visible), every other node's parts in turn.
(define (li-chk-exp e sc) (if (= (ast-tag e) "func") (li-chk-func e sc) (li-chk-kids e KIDS sc)))
(define (li-chk-kids e j sc)
  (if (> j (len e)) nil (or (li-chk-val (get e j) sc) (li-chk-kids e (+ j 1) sc))))
(define (li-chk-val v sc) (if (= (kind v) "table") (li-chk-exp v sc) nil))
(define (li-chk-func e sc) (li-chk-stats (ast-func-block e) KIDS (li-sc-names (ast-func-names e) KIDS sc) nil #f #f))

; Assignment to a <const> or <close> local: the target's name is the innermost one in scope.
(define (li-chk-targets ts j sc)
  (if (> j (len ts)) nil (or (li-chk-target (get ts j) sc) (li-chk-targets ts (+ j 1) sc))))
(define (li-chk-target t sc)
  (if (and (= (ast-tag t) "name") (li-const-name? (ast-name-id t) sc))
      (li-chk-err (ast-line t) (.. "attempt to assign to const variable '" (ast-name-id t) "'"))
      nil))

(define (li-chk-close ns j line)
  (cond ((> j (len ns)) nil)
        ((and (= (kind (get ns j)) "table") (= (ast-attrib-kind (get ns j)) "close"))
         (li-chk-err line "<close> variables are not supported"))
        (else (li-chk-close ns (+ j 1) line))))

; ---- labels and gotos, as lparser.c: a goto jumps back to a label before it in an enclosing
; block of its function, or forward to the first label after it in such a block; a forward jump
; may not enter the scope of a local, unless the label ends its block.

; The label named `name` at b[p], p from `from` to `to`, or nil.
(define (li-label-at b name p to)
  (cond ((> p to) nil)
        ((and (= (ast-tag (get b p)) "label") (= (ast-label-name (get b p)) name)) p)
        (else (li-label-at b name (+ p 1) to))))

; A label named `name` before b[i] in b or in the enclosing blocks of this function: its statement.
(define (li-earlier-label b i chain name)
  (let ((p (li-label-at b name KIDS (- i 1))))
    (if p (get b p) (li-earlier-in chain name))))

(define (li-earlier-in chain name)
  (if (not chain) nil
      (let ((f (chain-frame chain)))
        (let ((p (li-label-at (frame-block f) name KIDS (- (frame-at f) 1))))
          (if p (get (frame-block f) p) (li-earlier-in (chain-outer chain) name))))))

(define (li-chk-label s b i chain)
  (let ((e (li-earlier-label b i chain (ast-label-name s))))
    (if e (li-chk-err (ast-line s) (.. "label '" (ast-label-name s) "' already defined on line " (ast-line e))) nil)))

; Whether a label `name` is before the goto in one of the blocks of the chain.
(define (li-back-label? chain name)
  (and chain
       (or (li-label-at (frame-block (chain-frame chain)) name KIDS (- (frame-at (chain-frame chain)) 1))
           (li-back-label? (chain-outer chain) name))))

; The innermost block of the chain with a label `name` after its statement: {frame, p}, or nil.
(define (li-fwd-label chain name)
  (if (not chain) nil
      (let ((f (chain-frame chain)))
        (let ((p (li-label-at (frame-block f) name (+ (frame-at f) 1) (len (frame-block f)))))
          (if p (list f p) (li-fwd-label (chain-outer chain) name))))))

(define (li-chk-goto s here)
  (let ((name (ast-goto-name s)) (line (ast-line s)))
    (if (li-back-label? here name) nil
        (let ((hit (li-fwd-label here name)))
          (if hit
              (li-jump-scope (hit-frame hit) (hit-at hit) name line)
              (li-chk-err line (.. "no visible label '" name "' for <goto> at line " line)))))))

; A forward jump to the label b[p] of frame f: an error when a local is declared between the goto's
; statement and the label, unless the label ends its block (no local is then in scope) and the
; block is not a repeat body (its until sees the locals).
(define (li-jump-scope f p name gline)
  (let ((b (frame-block f)))
    (let ((l (li-local-between b (+ (frame-at f) 1) p)))
      (if (and l (or (frame-repeat f) (not (li-only-labels? b (+ p 1)))))
          (li-chk-err (ast-line (get b p)) (.. "<goto " name "> at line " gline " jumps into the scope of local '" l "'"))
          nil))))

; The first local declared in b[j..p), or #f.
(define (li-local-between b j p)
  (cond ((>= j p) #f)
        ((= (ast-tag (get b j)) "local") (li-name (get (ast-local-names (get b j)) KIDS)))
        ((= (ast-tag (get b j)) "localfunc") (ast-localfunc-name (get b j)))
        (else (li-local-between b (+ j 1) p))))

(define (li-only-labels? b j) (or (> j (len b)) (and (= (ast-tag (get b j)) "label") (li-only-labels? b (+ j 1)))))

; ---- the scope of the static pass ----

(define (li-sc-names ns j sc)
  (if (> j (len ns)) sc
      (let ((name (li-name (get ns j))) (const (= (kind (get ns j)) "table")))
        (li-sc-names ns (+ j 1) (li-sc-bind name const sc)))))

; A non-const binding only needs a scope entry when it masks an outer const binding. Omitting
; other non-const names keeps the lookup result false and avoids growing the validation scope.
(define (li-sc-bind name const sc)
  (if (or const (li-const-name? name sc)) (list name const sc) sc))

(define (li-sc-stat s sc)
  (let ((tag (ast-tag s)))
    (cond ((= tag "local") (li-sc-names (ast-local-names s) KIDS sc))
          ((= tag "localfunc") (li-sc-bind (ast-localfunc-name s) #f sc))
          (else sc))))

; The scope after the statements of block b from b[i]: every local they declare.
(define (li-sc-block b i sc) (if (> i (len b)) sc (li-sc-block b (+ i 1) (li-sc-stat (get b i) sc))))

(define (li-const-name? name sc)
  (cond ((not sc) #f)
        ((= (sc-name sc) name) (sc-const sc))
        (else (li-const-name? name (sc-outer sc)))))

; ---- the runtime's goto and label lookups (the static pass has checked them) ----

(define (li-goto s env)
  (let ((open (ic-lookup env (li-label-key (ast-goto-name s)))))
    (if open
        (let ((k (label-escape open))) (throw k nil))
        (fail (.. "lua-interp: no visible label '" (ast-goto-name s) "', which the static check refuses")))))
