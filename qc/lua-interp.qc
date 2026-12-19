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
                     "li-jump-scope" "li-local-between" "li-only-labels?" "li-sc-names" "li-sc-stat" "li-sc-block" "li-const-name?"))

(define (ic-ev e env) (li-ev e env))
(define (ic-body f env) (with-return (fn (ret) (li-block (get f 5) KIDS env ret nil FN-END))))

; The kids of a node start after its tag and line.
(define KIDS 3)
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
(define (li-var x env) (if (get (li-fact env FACT-LOCALS) x) (ic-var x env) (global-get x)))
(define (li-set x v env) (if (get (li-fact env FACT-LOCALS) x) (ic-set x v env) (global-set! x v)))
(define (li-fact env k) (get (ic-facts env) k))
; The `until` of a function's body: its end returns no values.
(define FN-END #t)
; A numeric for's body; one without a step has a nil kid before it, past the end a length sees.
(define FORNUM-BODY 7)

; ---- blocks and statements ----

(define (li-block b i env ret brk until)
  (if (> i (len b))
      (li-end until env ret brk)
      (let ((p (li-forward b i env)))
        (if p
            (li-region b i p env ret brk until)
            (li-statement b i env ret brk until)))))

(define (li-statement b i env ret brk until)
      (let ((s (get b i)) (tag (get (get b i) 1)))
        (cond ((= tag "local") (li-local s KIDS b i env env ret brk until))
              ((= tag "localfunc")
               (let ((c (cell nil (get s 3))))
                 (let ((inner (ic-extend env (get s 3) c)))
                   (cell-set! c (li-func (get s 4) inner))
                   (li-block b (+ i 1) inner ret brk until))))
              ((= tag "return") (at (get s 2) (li-return (get s 3) env ret)))
              ((= tag "label") (li-label b i env ret brk until))
              (else (at (get s 2) (li-stat s env ret brk)) (li-block b (+ i 1) env ret brk until)))))

; The end of a block: nil, for repeat's body its test, for a function's body no values.
(define (li-end until env ret brk)
  (cond ((= until FN-END) (call* throw ret))
        (until (if (li-ev until env) (throw brk nil)))
        (else nil)))

; local names = exprs: each name a cell of its expression, evaluated in the scope before them.
(define (li-local s j b i env inner ret brk until)
  (let ((names (get s 3)) (exprs (get s 4)))
    (cond ((> j (len names)) (li-effects exprs j env) (li-block b (+ i 1) inner ret brk until))
          ((and (= j (len exprs)) (< j (len names)) (li-multi? exprs))
           (li-local-values s j b i env inner ret brk until))
          (else (let ((c (cell (at (get s 2) (li-ev-at exprs j env)) (li-name (get names j)) (ic-mut? (li-name (get names j)) env))))
          (li-local s (+ j 1) b i env (ic-extend inner (li-name (get names j)) c) ret brk until))))))

; Whether the last of a list of expressions passes all its values.
(define MULTI (tag-set '("call" "method" "vararg")))
(define (li-multi? es) (and (>= (len es) KIDS) (get MULTI (get (get es (len es)) 1))))

; The names from j on bound to the values of the last expression.
(define (li-local-values s j b i env inner ret brk until)
  (let ((ns (get s 3)) (e (get (get s 4) j)))
    (values-cells (li-params ns j env) (fn () (li-ev e env))
      (fn (cs) (li-block b (+ i 1) (ic-bind (li-params ns j env) cs 1 inner) ret brk until)))))

; The names ns[j..] as the static list (name mut rest).
(define (li-params ns j env)
  (if (> j (len ns)) nil (list (li-name (get ns j)) (ic-mut? (li-name (get ns j)) env) (li-params ns (+ j 1) env))))

; A name, or an attributed name {attrib, line, name, attribute}.
(define (li-name x) (if (= (kind x) "string") x (get x 3)))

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
  (let ((tag (get s 1)))
    (cond ((= tag "callstat") (li-ev (get s 3) env) nil)
          ((= tag "assign") (li-assign (get s 3) (get s 4) KIDS env))
          ((= tag "if") (li-if s KIDS env ret brk))
          ((= tag "while")
           (with-break (fn (k) (while (li-ev (get s 3) env) (li-block (get s 4) KIDS env ret k nil)))))
          ((= tag "repeat")
           (with-break (fn (k) (while #t (li-block (get s 3) KIDS env ret k (get s 4))))))
          ((= tag "fornum")
           (with-break (fn (k) (for (x (li-ev (get s 4) env) (li-ev (get s 5) env) (li-step s env))
                                 (let ((c (cell x (get s 3) (ic-mut? (get s 3) env)))) (li-block (get s FORNUM-BODY) KIDS (ic-extend env (get s 3) c) ret k nil))))))
          ((= tag "function") (li-store (get s 3) (li-ev (get s 4) env) env))
          ((= tag "forin") (with-break (fn (k) (li-forin s env ret k))))
          ((= tag "break") (if brk (throw brk nil) (fail "lua-interp: a break outside a loop, which the static check refuses")))
          ((= tag "goto") (li-goto s env))
          ((= tag "do") (li-block (get s 3) KIDS env ret brk nil))
          (else (fail (.. "lua-interp: no statement " tag))))))

(define (li-step s env) (if (get s 6) (li-ev (get s 6) env) 1))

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
        (else (let ((c (cell (li-ev-at es j env) nil #f)))
                (li-assign ts es (+ j 1) env)
                (li-store (get ts j) (cell-get c) env)))))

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
  (let ((es (get s 4)))
    (if (= (len es) KIDS)
        (let-values ((f st ctl) (li-ev (get es KIDS) env)) (li-forin-body s f st ctl env ret k))
        (li-forin-body s (li-ev-at es 3 env) (li-ev-at es 4 env) (li-ev-at es 5 env) env ret k))))

(define (li-forin-body s f st ctl env ret k)
  (forin-cells (li-params (get s 3) KIDS env) f st ctl
    (fn (cs) (li-block (get s 5) KIDS (ic-bind (li-params (get s 3) KIDS env) cs 1 env) ret k nil))))

(define (li-store t v env)
  (if (= (get t 1) "name")
      (li-set (get t 3) v env)
      (put! (li-ev (get t 3) env) (li-ev (get t 4) env) v)))

; ---- expressions ----

(define (li-ev e env)
  (let ((tag (get e 1)))
    (cond ((= tag "name") (li-var (get e 3) env))
          ((= tag "index") (get (li-ev (get e 3) env) (li-ev (get e 4) env)))
          ((= tag "call") (li-call (li-ev (get e 3) env) (get e 4) env))
          ((= tag "method") (ic-method (li-ev (get e 3) env) (get e 4) (get e 5) KIDS env))
          ((= tag "and") (and (li-ev (get e 3) env) (li-ev (get e 4) env)))
          ((= tag "or") (or (li-ev (get e 3) env) (li-ev (get e 4) env)))
          ((= tag "func") (li-func e env))
          ((= tag "vararg") (let ((va (ic-lookup env "..."))) (va-all va)))
          ((= tag "table") (li-table e env))
          ((= tag "paren") (li-paren (get e 3) env))
          (else (li-const e tag env)))))

; (e): one value of e. A let keeps one value of a call; any other expression has one.
(define (li-paren e env)
  (if (get MULTI (get e 1)) (let ((v (li-ev e env))) v) (li-ev e env)))

(define (li-call f es env) (if (li-multi? es) (ic-call* f es KIDS env) (ic-call f es KIDS env)))

; A func node {func, line, names, vararg, block, name}.
(define (li-func e env) (if (get e 4) (ic-fn-va (get e 3) KIDS e env) (ic-fn (get e 3) KIDS e env)))

(define (li-const e tag env)
  (cond ((= tag "nil") nil)
        ((= tag "true") #t)
        ((= tag "false") #f)
        ((or (= tag "int") (= tag "float") (= tag "str")) (get e 3))
        (else (li-op e tag env))))

; Operators: Lua's names for the VM's operations.
(define (li-op e tag env)
  (cond ((= tag "neg") (ic-prim1 "-" (li-ev (get e 3) env)))
        ((= tag "not") (not (li-ev (get e 3) env)))
        ((= tag "len") (ic-prim1 "len" (li-ev (get e 3) env)))
        ((= tag "bnot") (ic-prim1 "~" (li-ev (get e 3) env)))
        ((= tag "==") (= (li-ev (get e 3) env) (li-ev (get e 4) env)))
        ((= tag "~=") (not (= (li-ev (get e 3) env) (li-ev (get e 4) env))))
        (else (ic-prim2 tag (li-ev (get e 3) env) (li-ev (get e 4) env)))))

; {items..., fields...}: a new table, items at 1, 2, ..., then each field.
(define (li-table e env)
  (if (li-multi? (get e 3))
      (let ((t (li-list (get e 3) env)))
        (li-fields t (get e 4) KIDS env)
        t)
      (let ((t (table)))
        (li-items t (get e 3) KIDS env)
        (li-fields t (get e 4) KIDS env)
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
        (put! t (li-ev (get f 3) env) (li-ev (get f 4) env))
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
  (and (li-fact env FACT-GOTOS) (not (= (get (get b i) 1) "label"))
       (li-furthest b (+ i 1) (li-gotos (get b i) nil) env #f)))

(define (li-furthest b j targets env best)
  (cond ((> j (len b)) best)
        ((and (= (get (get b j) 1) "label") (li-member? (get (get b j) 3) targets)
              (not (ic-lookup env (li-label-key (get (get b j) 3)))))
         (li-furthest b (+ j 1) targets env j))
        (else (li-furthest b (+ j 1) targets env best))))

; b[i..p) as a region a goto to the label b[p] leaves, then the block from the label on.
(define (li-region b i p env ret brk until)
  (with-goto (fn (k) (li-block b i (ic-extend env (li-label-key (get (get b p) 3)) (list k b)) ret brk nil)))
  (li-block b p env ret brk until))

; At a label: the end of its region when one is open, a loop when a later statement jumps back.
(define (li-label b i env ret brk until)
  (let ((name (get (get b i) 3)))
    (cond ((let ((open (ic-lookup env (li-label-key name)))) (and open (= (get open 2) b))) nil)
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
      (let ((a (li-gotos-from t 1 (if (= (get t 1) "goto") (list (get t 3) acc) acc))))
        (if (= (get t 1) "fornum") (li-gotos (get t FORNUM-BODY) a) a))
      acc))

(define (li-gotos-from t i acc) (if (> i (len t)) acc (li-gotos-from t (+ i 1) (li-gotos (get t i) acc))))

; ---- assigned names: a local no assignment names is immutable, so its facts outlive every use ----

(define (ic-mut? name env) (= (get (li-fact env FACT-MUTS) name) #t))

(define (li-member? name names)
  (cond ((not names) #f)
        ((= (get names 1) name) #t)
        (else (li-member? name (get names 2)))))

; The chunk's assigned names (the parser lists them) as a set.
(define (li-names-set names i acc) (if (> i (len names)) acc (li-names-set names (+ i 1) (assoc acc (get names i) #t))))

; A chunk {chunk, line, block, name, assigned names, has a goto, declared names}: its block, run as the main
; function's body. Lua's compile-time errors come first: the static pass checks the whole chunk, and a
; refused chunk is the refusal alone, `(fail "name:line: message")` (the loader reports it at load).
(define (li-run chunk)
  (let ((bad (li-chk-chunk chunk)))
    (if bad
        (fail (.. (get chunk 4) ":" (get bad 1) ": " (get bad 2)))
        (with-return (fn (ret)
          (li-block (get chunk 3) KIDS (list FACTS #f #f (list (li-names-set (get chunk 5) KIDS (list)) (get chunk 6) (get chunk 4) (li-names-set (get chunk 7) KIDS (list)))) ret nil FN-END))))))

; ---- compile-time errors: Lua's, found by one static pass over the whole chunk before it runs
; (li-chk-stats), so an error is raised at load, whether or not the code runs. A check returns the
; first error in source order as {line, message}, or nil; `or` passes the first one up.
;
; The scope sc is the names in scope, innermost first: {name, const, outer}. The chain is the
; blocks around the code checked, innermost first: each {block, j, repeat body, outer}, j the
; statement of that block that holds the code. A label of such a block before j is visible to a
; goto backward, one after j forward. inloop says a loop of the function encloses the code.

(define (li-chk-err line msg) (list line msg))

; The first error of the chunk's block, or nil.
(define (li-chk-chunk chunk) (li-chk-stats (get chunk 3) KIDS nil nil #f #f))

; The statements of block b from b[i] on, checked in the scope sc.
(define (li-chk-stats b i sc chain inloop rep)
  (if (> i (len b)) nil
      (let ((s (get b i)))
        (or (li-chk-stat s b i sc chain inloop rep)
            (li-chk-stats b (+ i 1) (li-sc-stat s sc) chain inloop rep)))))

(define (li-chk-stat s b i sc chain inloop rep)
  (let ((tag (get s 1)))
    (cond ((= tag "callstat") (li-chk-exp (get s 3) sc))
          ((= tag "assign") (or (li-chk-targets (get s 3) KIDS sc) (li-chk-kids s KIDS sc)))
          ((= tag "local") (or (li-chk-kids s KIDS sc) (li-chk-close (get s 3) KIDS (get s 2))))
          ((= tag "if") (li-chk-if s KIDS sc (li-here b i rep chain) inloop))
          ((= tag "return") (li-chk-kids s KIDS sc))
          ((= tag "localfunc") (li-chk-func (get s 4) (li-sc-stat s sc)))
          ((= tag "function") (or (li-chk-target (get s 3) sc) (li-chk-exp (get s 4) sc)))
          ((= tag "while") (or (li-chk-exp (get s 3) sc) (li-chk-stats (get s 4) KIDS sc (li-here b i rep chain) #t #f)))
          ((= tag "repeat")
           (or (li-chk-stats (get s 3) KIDS sc (li-here b i rep chain) #t #t) (li-chk-exp (get s 4) (li-sc-block (get s 3) KIDS sc))))
          ((= tag "fornum")
           (or (li-chk-val (get s 4) sc) (li-chk-val (get s 5) sc) (li-chk-val (get s 6) sc)
               (li-chk-stats (get s FORNUM-BODY) KIDS (list (get s 3) #f sc) (li-here b i rep chain) #t #f)))
          ((= tag "forin")
           (or (li-chk-exp (get s 4) sc) (li-chk-stats (get s 5) KIDS (li-sc-names (get s 3) KIDS sc) (li-here b i rep chain) #t #f)))
          ((= tag "do") (li-chk-stats (get s 3) KIDS sc (li-here b i rep chain) inloop #f))
          ((= tag "break") (if inloop nil (li-chk-err (get s 2) (.. "break outside loop at line " (get s 2)))))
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
(define (li-chk-exp e sc) (if (= (get e 1) "func") (li-chk-func e sc) (li-chk-kids e KIDS sc)))
(define (li-chk-kids e j sc)
  (if (> j (len e)) nil (or (li-chk-val (get e j) sc) (li-chk-kids e (+ j 1) sc))))
(define (li-chk-val v sc) (if (= (kind v) "table") (li-chk-exp v sc) nil))
(define (li-chk-func e sc) (li-chk-stats (get e 5) KIDS (li-sc-names (get e 3) KIDS sc) nil #f #f))

; Assignment to a <const> or <close> local: the target's name is the innermost one in scope.
(define (li-chk-targets ts j sc)
  (if (> j (len ts)) nil (or (li-chk-target (get ts j) sc) (li-chk-targets ts (+ j 1) sc))))
(define (li-chk-target t sc)
  (if (and (= (get t 1) "name") (li-const-name? (get t 3) sc))
      (li-chk-err (get t 2) (.. "attempt to assign to const variable '" (get t 3) "'"))
      nil))

(define (li-chk-close ns j line)
  (cond ((> j (len ns)) nil)
        ((and (= (kind (get ns j)) "table") (= (get (get ns j) 4) "close"))
         (li-chk-err line "<close> variables are not supported"))
        (else (li-chk-close ns (+ j 1) line))))

; ---- labels and gotos, as lparser.c: a goto jumps back to a label before it in an enclosing
; block of its function, or forward to the first label after it in such a block; a forward jump
; may not enter the scope of a local, unless the label ends its block.

; The label named `name` at b[p], p from `from` to `to`, or nil.
(define (li-label-at b name p to)
  (cond ((> p to) nil)
        ((and (= (get (get b p) 1) "label") (= (get (get b p) 3) name)) p)
        (else (li-label-at b name (+ p 1) to))))

; A label named `name` before b[i] in b or in the enclosing blocks of this function: its statement.
(define (li-earlier-label b i chain name)
  (let ((p (li-label-at b name KIDS (- i 1))))
    (if p (get b p) (li-earlier-in chain name))))

(define (li-earlier-in chain name)
  (if (not chain) nil
      (let ((f (get chain 1)))
        (let ((p (li-label-at (get f 1) name KIDS (- (get f 2) 1))))
          (if p (get (get f 1) p) (li-earlier-in (get chain 2) name))))))

(define (li-chk-label s b i chain)
  (let ((e (li-earlier-label b i chain (get s 3))))
    (if e (li-chk-err (get s 2) (.. "label '" (get s 3) "' already defined on line " (get e 2))) nil)))

; Whether a label `name` is before the goto in one of the blocks of the chain.
(define (li-back-label? chain name)
  (and chain
       (or (li-label-at (get (get chain 1) 1) name KIDS (- (get (get chain 1) 2) 1))
           (li-back-label? (get chain 2) name))))

; The innermost block of the chain with a label `name` after its statement: {frame, p}, or nil.
(define (li-fwd-label chain name)
  (if (not chain) nil
      (let ((f (get chain 1)))
        (let ((p (li-label-at (get f 1) name (+ (get f 2) 1) (len (get f 1)))))
          (if p (list f p) (li-fwd-label (get chain 2) name))))))

(define (li-chk-goto s here)
  (let ((name (get s 3)) (line (get s 2)))
    (if (li-back-label? here name) nil
        (let ((hit (li-fwd-label here name)))
          (if hit
              (li-jump-scope (get hit 1) (get hit 2) name line)
              (li-chk-err line (.. "no visible label '" name "' for <goto> at line " line)))))))

; A forward jump to the label b[p] of frame f: an error when a local is declared between the goto's
; statement and the label, unless the label ends its block (no local is then in scope) and the
; block is not a repeat body (its until sees the locals).
(define (li-jump-scope f p name gline)
  (let ((b (get f 1)))
    (let ((l (li-local-between b (+ (get f 2) 1) p)))
      (if (and l (or (get f 3) (not (li-only-labels? b (+ p 1)))))
          (li-chk-err (get (get b p) 2) (.. "<goto " name "> at line " gline " jumps into the scope of local '" l "'"))
          nil))))

; The first local declared in b[j..p), or #f.
(define (li-local-between b j p)
  (cond ((>= j p) #f)
        ((= (get (get b j) 1) "local") (li-name (get (get (get b j) 3) KIDS)))
        ((= (get (get b j) 1) "localfunc") (get (get b j) 3))
        (else (li-local-between b (+ j 1) p))))

(define (li-only-labels? b j) (or (> j (len b)) (and (= (get (get b j) 1) "label") (li-only-labels? b (+ j 1)))))

; ---- the scope of the static pass ----

(define (li-sc-names ns j sc)
  (if (> j (len ns)) sc
      (li-sc-names ns (+ j 1) (list (li-name (get ns j)) (= (kind (get ns j)) "table") sc))))

(define (li-sc-stat s sc)
  (let ((tag (get s 1)))
    (cond ((= tag "local") (li-sc-names (get s 3) KIDS sc))
          ((= tag "localfunc") (list (get s 3) #f sc))
          (else sc))))

; The scope after the statements of block b from b[i]: every local they declare.
(define (li-sc-block b i sc) (if (> i (len b)) sc (li-sc-block b (+ i 1) (li-sc-stat (get b i) sc))))

(define (li-const-name? name sc)
  (cond ((not sc) #f)
        ((= (get sc 1) name) (get sc 2))
        (else (li-const-name? name (get sc 3)))))

; ---- the runtime's goto and label lookups (the static pass has checked them) ----

(define (li-goto s env)
  (let ((open (ic-lookup env (li-label-key (get s 3)))))
    (if open
        (let ((k (get open 1))) (throw k nil))
        (fail (.. "lua-interp: no visible label '" (get s 3) "', which the static check refuses")))))
