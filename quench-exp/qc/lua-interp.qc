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
; in the block's scope.

(define STRUCTURAL '("li-ev" "li-block" "li-statement" "li-region" "li-label" "li-stat" "li-local" "li-effects" "li-if" "li-assign"
                     "li-store" "li-table" "li-fields" "li-items" "li-op" "li-end" "li-return"
                     "ic-ev" "ic-body" "li-const" "li-ev-at" "li-step" "li-func" "li-call"
                     "li-local-values" "li-assign-values" "li-forin" "li-forin-body" "li-list" "li-paren"))

(define (ic-ev e env) (li-ev e env))
(define (ic-body f env) (with-return (fn (ret) (li-block (get f 5) KIDS env ret nil nil))))

; The kids of a node start after its tag and line.
(define KIDS 3)
; A numeric for's body; one without a step has a nil kid before it, past the end a length sees.
(define FORNUM-BODY 7)

; ---- blocks and statements ----

(define (li-block b i env ret brk until)
  (if (> i (len b))
      (li-end until env brk)
      (let ((p (li-forward b i env)))
        (if p
            (li-region b i p env ret brk until)
            (li-statement b i env ret brk until)))))

(define (li-statement b i env ret brk until)
      (let ((s (get b i)) (tag (get (get b i) 1)))
        (cond ((= tag "local") (li-local s KIDS b i env env ret brk until))
              ((= tag "localfunc")
               (let ((c (cell nil (get s 3))))
                 (let ((inner (list (get s 3) c env)))
                   (cell-set! c (li-func (get s 4) inner))
                   (li-block b (+ i 1) inner ret brk until))))
              ((= tag "return") (at (get s 2) (li-return (get s 3) env ret)))
              ((= tag "label") (li-label b i env ret brk until))
              (else (at (get s 2) (li-stat s env ret brk)) (li-block b (+ i 1) env ret brk until)))))

; The end of a block: nil, or for repeat's body its test.
(define (li-end until env brk)
  (if until (if (li-ev until env) (throw brk nil)) nil))

; local names = exprs: each name a cell of its expression, evaluated in the scope before them.
(define (li-local s j b i env inner ret brk until)
  (let ((names (get s 3)) (exprs (get s 4)))
    (cond ((> j (len names)) (li-effects exprs j env) (li-block b (+ i 1) inner ret brk until))
          ((and (= j (len exprs)) (< j (len names)) (li-multi? exprs))
           (li-local-values s j b i env inner ret brk until))
          (else (let ((c (cell (at (get s 2) (li-ev-at exprs j env)) (li-name (get names j)) (ic-mut? (li-name (get names j)) env))))
          (li-local s (+ j 1) b i env (list (li-name (get names j)) c inner) ret brk until))))))

; Whether the last of a list of expressions passes all its values.
(define MULTI (tag-set '("call" "method" "vararg")))
(define (li-multi? es) (and (>= (len es) KIDS) (get MULTI (get (get es (len es)) 1))))

; The names from j on bound to the values of the last expression (2 to 4 of them).
(define (li-local-values s j b i env inner ret brk until)
  (let ((ns (get s 3)) (e (get (get s 4) j)) (m (- (len (get s 3)) (- j 1))))
    (cond ((= m 2)
           (let-values ((x1 x2) (li-ev e env))
             (let ((c1 (cell x1 (li-name (get ns j)) (ic-mut? (li-name (get ns j)) env))) (c2 (cell x2 (li-name (get ns (+ j 1))) (ic-mut? (li-name (get ns (+ j 1))) env))))
               (li-block b (+ i 1) (list (li-name (get ns (+ j 1))) c2 (list (li-name (get ns j)) c1 inner))
                         ret brk until))))
          ((= m 3)
           (let-values ((x1 x2 x3) (li-ev e env))
             (let ((c1 (cell x1 (li-name (get ns j)) (ic-mut? (li-name (get ns j)) env))) (c2 (cell x2 (li-name (get ns (+ j 1))) (ic-mut? (li-name (get ns (+ j 1))) env))) (c3 (cell x3 (li-name (get ns (+ j 2))) (ic-mut? (li-name (get ns (+ j 2))) env))))
               (li-block b (+ i 1) (list (li-name (get ns (+ j 2))) c3 (list (li-name (get ns (+ j 1))) c2
                                         (list (li-name (get ns j)) c1 inner)))
                         ret brk until))))
          ((= m 4)
           (let-values ((x1 x2 x3 x4) (li-ev e env))
             (let ((c1 (cell x1 (li-name (get ns j)) (ic-mut? (li-name (get ns j)) env))) (c2 (cell x2 (li-name (get ns (+ j 1))) (ic-mut? (li-name (get ns (+ j 1))) env))) (c3 (cell x3 (li-name (get ns (+ j 2))) (ic-mut? (li-name (get ns (+ j 2))) env))) (c4 (cell x4 (li-name (get ns (+ j 3))) (ic-mut? (li-name (get ns (+ j 3))) env))))
               (li-block b (+ i 1) (list (li-name (get ns (+ j 3))) c4 (list (li-name (get ns (+ j 2))) c3
                                         (list (li-name (get ns (+ j 1))) c2 (list (li-name (get ns j)) c1 inner))))
                         ret brk until))))
          (else (fail "lua-interp: a local of more than four values from one expression")))))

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
          ((= n 1) (call* throw ret (li-ev (get es KIDS) env)))
          ((= n 2) (call* throw ret (li-ev (get es 3) env) (li-ev (get es 4) env)))
          ((= n 3) (call* throw ret (li-ev (get es 3) env) (li-ev (get es 4) env) (li-ev (get es 5) env)))
          ((= n 4) (call* throw ret (li-ev (get es 3) env) (li-ev (get es 4) env) (li-ev (get es 5) env)
                          (li-ev (get es 6) env)))
          (else (fail "lua-interp: a return of more than four expressions")))))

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
                                 (let ((c (cell x (get s 3) (ic-mut? (get s 3) env)))) (li-block (get s FORNUM-BODY) KIDS (list (get s 3) c env) ret k nil))))))
          ((= tag "function") (li-store (get s 3) (li-ev (get s 4) env) env))
          ((= tag "forin") (with-break (fn (k) (li-forin s env ret k))))
          ((= tag "break") (throw brk nil))
          ((= tag "goto") (let ((k (get (ic-lookup env (li-label-key (get s 3))) 1))) (throw k nil)))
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
  (let ((ns (get s 3)) (b (get s 5)) (n (- (len (get s 3)) (- KIDS 1))))
    (cond ((= n 1) (forin (x1) (f st ctl)
                     (let ((c1 (cell x1 (get ns 3) (ic-mut? (get ns 3) env)))) (li-block b KIDS (list (get ns 3) c1 env) ret k nil))))
          ((= n 2) (forin (x1 x2) (f st ctl)
                     (let ((c1 (cell x1 (get ns 3) (ic-mut? (get ns 3) env))) (c2 (cell x2 (get ns 4) (ic-mut? (get ns 4) env))))
                       (li-block b KIDS (list (get ns 4) c2 (list (get ns 3) c1 env)) ret k nil))))
          ((= n 3) (forin (x1 x2 x3) (f st ctl)
                     (let ((c1 (cell x1 (get ns 3) (ic-mut? (get ns 3) env))) (c2 (cell x2 (get ns 4) (ic-mut? (get ns 4) env))) (c3 (cell x3 (get ns 5) (ic-mut? (get ns 5) env))))
                       (li-block b KIDS (list (get ns 5) c3 (list (get ns 4) c2 (list (get ns 3) c1 env))) ret k nil))))
          (else (fail "lua-interp: a generic for of more than three names")))))

(define (li-store t v env)
  (if (= (get t 1) "name")
      (ic-set (get t 3) v env)
      (put! (li-ev (get t 3) env) (li-ev (get t 4) env) v)))

; ---- expressions ----

(define (li-ev e env)
  (let ((tag (get e 1)))
    (cond ((= tag "name") (ic-var (get e 3) env))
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

; Items whose last passes all its values: one list* (up to nine items).
(define (li-list items env)
  (let ((n (- (len items) (- KIDS 1))))
    (cond ((= n 1) (list* (li-ev (get items 3) env)))
          ((= n 2) (list* (li-ev (get items 3) env) (li-ev (get items 4) env)))
          ((= n 3) (list* (li-ev (get items 3) env) (li-ev (get items 4) env) (li-ev (get items 5) env)))
          ((= n 4) (list* (li-ev (get items 3) env) (li-ev (get items 4) env) (li-ev (get items 5) env) (li-ev (get items 6) env)))
          ((= n 5) (list* (li-ev (get items 3) env) (li-ev (get items 4) env) (li-ev (get items 5) env) (li-ev (get items 6) env) (li-ev (get items 7) env)))
          ((= n 6) (list* (li-ev (get items 3) env) (li-ev (get items 4) env) (li-ev (get items 5) env) (li-ev (get items 6) env) (li-ev (get items 7) env) (li-ev (get items 8) env)))
          ((= n 7) (list* (li-ev (get items 3) env) (li-ev (get items 4) env) (li-ev (get items 5) env) (li-ev (get items 6) env) (li-ev (get items 7) env) (li-ev (get items 8) env) (li-ev (get items 9) env)))
          ((= n 8) (list* (li-ev (get items 3) env) (li-ev (get items 4) env) (li-ev (get items 5) env) (li-ev (get items 6) env) (li-ev (get items 7) env) (li-ev (get items 8) env) (li-ev (get items 9) env) (li-ev (get items 10) env)))
          ((= n 9) (list* (li-ev (get items 3) env) (li-ev (get items 4) env) (li-ev (get items 5) env) (li-ev (get items 6) env) (li-ev (get items 7) env) (li-ev (get items 8) env) (li-ev (get items 9) env) (li-ev (get items 10) env) (li-ev (get items 11) env)))
          (else (fail "lua-interp: a table of more than nine items before a multiple value")))))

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
; with a goto (GOTOS, found by the same walk as the assigned names).

(define GOTOS "%gotos")

(define (li-label-key name) (.. "::" name))

; The index of the furthest label after b[i] that b[i] jumps to and no region opened yet.
(define (li-forward b i env)
  (and (ic-lookup env GOTOS) (not (= (get (get b i) 1) "label"))
       (li-furthest b (+ i 1) (li-gotos (get b i) nil) env #f)))

(define (li-furthest b j targets env best)
  (cond ((> j (len b)) best)
        ((and (= (get (get b j) 1) "label") (li-member? (get (get b j) 3) targets)
              (not (ic-lookup env (li-label-key (get (get b j) 3)))))
         (li-furthest b (+ j 1) targets env j))
        (else (li-furthest b (+ j 1) targets env best))))

; b[i..p) as a region a goto to the label b[p] leaves, then the block from the label on.
(define (li-region b i p env ret brk until)
  (with-goto (fn (k) (li-block b i (list (li-label-key (get (get b p) 3)) (list k b) env) ret brk nil)))
  (li-block b p env ret brk until))

; At a label: the end of its region when one is open, a loop when a later statement jumps back.
(define (li-label b i env ret brk until)
  (let ((name (get (get b i) 3)))
    (cond ((let ((open (ic-lookup env (li-label-key name)))) (and open (= (get open 2) b))) nil)
          ((li-jumps-back? b (+ i 1) name)
           (with-break (fn (out)
             (while #t
               (with-goto (fn (again)
                 (li-block b (+ i 1) (list (li-label-key name) (list again nil) env) ret brk until)
                 (throw out nil)))))))
          (else (li-block b (+ i 1) env ret brk until)))))

(define (li-jumps-back? b j name)
  (and (<= j (len b)) (or (li-member? name (li-gotos (get b j) nil)) (li-jumps-back? b (+ j 1) name))))

; The labels the gotos in tree t name, added to acc.
(define (li-gotos t acc)
  (if (= (kind t) "table")
      (let ((a (if (= (get t 1) "goto") (list (get t 3) acc) acc)) (i 1))
        (while (<= i (len t))
          (set! a (li-gotos (get t i) a))
          (set! i (+ i 1)))
        (if (= (get t 1) "fornum") (li-gotos (get t FORNUM-BODY) a) a))
      acc))

; ---- assigned names: a local no assignment names is immutable, so its facts outlive every use ----

; The environment entry holding the chunk's assigned names, a static list (name rest). Lua
; names never contain "%", so no local shadows it.
(define MUTS "%muts")

(define (ic-mut? name env) (li-member? name (ic-lookup env MUTS)))

(define (li-member? name names)
  (cond ((not names) #f)
        ((= (get names 1) name) #t)
        (else (li-member? name (get names 2)))))

; The names the assignments and function statements in tree t target, added to acc.
(define (li-assigned t acc)
  (if (= (kind t) "table")
      (let ((a (li-assigned-at t acc)) (i 1))
        (while (<= i (len t))
          (set! a (li-assigned (get t i) a))
          (set! i (+ i 1)))
        a)
      acc))

(define (li-assigned-at t acc)
  (cond ((= (get t 1) "assign") (li-targets (get t 3) KIDS acc))
        ((= (get t 1) "function") (li-target (get t 3) acc))
        ((= (get t 1) "fornum") (li-assigned (get t FORNUM-BODY) acc))
        ((= (get t 1) "goto") (list GOTOS acc))
        (else acc)))

(define (li-targets ts j acc)
  (if (> j (len ts)) acc (li-targets ts (+ j 1) (li-target (get ts j) acc))))

(define (li-target t acc) (if (= (get t 1) "name") (list (get t 3) acc) acc))

; A chunk {chunk, line, block}: its block, run as the main function's body.
(define (li-run chunk)
  (let ((names (li-assigned chunk nil)))
    (with-return (fn (ret)
      (li-block (get chunk 3) KIDS (list MUTS names (list GOTOS (li-member? GOTOS names) nil)) ret nil nil)))))
