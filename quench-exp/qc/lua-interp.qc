; lua-interp.qc: Lua's definition, an interpreter of the Lua AST (src/tree.rs: a node is
; {tag, line, kids...}) in mix's subject language, over interp-core.qc (loaded first), which it
; shares with QuenchCode. Its entry, (li-run chunk), runs a chunk. Specialized to a chunk it is
; the chunk in QuenchCode (the first projection), one VM operation per Lua operation; mix
; specialized to it is the Lua compiler (the second).
;
; What Lua adds to the core: statements and blocks (a local scopes over the rest of its block),
; return and break as escapes, the numeric for, method calls, its operator names and table
; constructors. Its values and operations are the VM's own, so metamethods, coercions and
; int/float arithmetic come with them.
;
; A block runs as (li-block b i env ret brk until): its statements from b[i], `ret` the escape of
; the enclosing function, `brk` of the innermost loop, `until` repeat's test, checked at the end
; in the block's scope.

(define STRUCTURAL '("li-ev" "li-block" "li-stat" "li-local" "li-effects" "li-if" "li-assign"
                     "li-store" "li-table" "li-fields" "li-items" "li-op" "li-end" "li-return"
                     "ic-ev" "ic-body" "li-const" "li-ev-at" "li-step"))

(define (ic-ev e env) (li-ev e env))
(define (ic-body f env) (with-return (fn (ret) (li-block (get f 5) KIDS env ret nil nil))))

; The kids of a node start after its tag and line.
(define KIDS 3)

; ---- blocks and statements ----

(define (li-block b i env ret brk until)
  (if (> i (len b))
      (li-end until env brk)
      (let ((s (get b i)) (tag (get (get b i) 1)))
        (cond ((= tag "local") (li-local s KIDS b i env env ret brk until))
              ((= tag "localfunc")
               (let ((c (cell nil)))
                 (let ((inner (list (get s 3) c env)))
                   (cell-set! c (ic-fn (get (get s 4) 3) KIDS (get s 4) inner))
                   (li-block b (+ i 1) inner ret brk until))))
              ((= tag "return") (li-return (get s 3) env ret))
              (else (li-stat s env ret brk) (li-block b (+ i 1) env ret brk until))))))

; The end of a block: nil, or for repeat's body its test.
(define (li-end until env brk)
  (if until (if (li-ev until env) (throw brk nil)) nil))

; local names = exprs: each name a cell of its expression, evaluated in the scope before them.
(define (li-local s j b i env inner ret brk until)
  (let ((names (get s 3)) (exprs (get s 4)))
    (if (> j (len names))
        (do (li-effects exprs j env) (li-block b (+ i 1) inner ret brk until))
        (let ((c (cell (li-ev-at exprs j env))))
          (li-local s (+ j 1) b i env (list (li-name (get names j)) c inner) ret brk until)))))

; A name, or an attributed name {attrib, line, name, attribute}.
(define (li-name x) (if (= (kind x) "string") x (get x 3)))

(define (li-ev-at es j env) (if (<= j (len es)) (li-ev (get es j) env) nil))

; Expressions past the names: evaluated for their effects.
(define (li-effects es j env)
  (if (<= j (len es)) (do (li-ev (get es j) env) (li-effects es (+ j 1) env))))

(define (li-return es env ret)
  (throw ret (li-ev-at es KIDS env)))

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
                                 (let ((c (cell x))) (li-block (get s 7) KIDS (list (get s 3) c env) ret k nil))))))
          ((= tag "function") (li-store (get s 3) (li-ev (get s 4) env) env))
          ((= tag "break") (throw brk nil))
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
        ((= (len ts) KIDS) (li-store (get ts j) (li-ev-at es j env) env) (li-effects es (+ j 1) env))
        (else (let ((c (cell (li-ev-at es j env))))
                (li-assign ts es (+ j 1) env)
                (li-store (get ts j) (cell-get c) env)))))

(define (li-store t v env)
  (if (= (get t 1) "name")
      (ic-set (get t 3) v env)
      (put! (li-ev (get t 3) env) (li-ev (get t 4) env) v)))

; ---- expressions ----

(define (li-ev e env)
  (let ((tag (get e 1)))
    (cond ((= tag "name") (ic-var (get e 3) env))
          ((= tag "index") (get (li-ev (get e 3) env) (li-ev (get e 4) env)))
          ((= tag "call") (ic-call (li-ev (get e 3) env) (get e 4) KIDS env))
          ((= tag "method") (ic-method (li-ev (get e 3) env) (get e 4) (get e 5) KIDS env))
          ((= tag "and") (and (li-ev (get e 3) env) (li-ev (get e 4) env)))
          ((= tag "or") (or (li-ev (get e 3) env) (li-ev (get e 4) env)))
          ((= tag "func") (ic-fn (get e 3) KIDS e env))
          ((= tag "table") (li-table e env))
          ((= tag "paren") (li-ev (get e 3) env))
          (else (li-const e tag env)))))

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
  (let ((t (table)))
    (li-items t (get e 3) KIDS env)
    (li-fields t (get e 4) KIDS env)
    t))

(define (li-items t items j env)
  (if (<= j (len items))
      (do (put! t (- j (- KIDS 1)) (li-ev (get items j) env))
          (li-items t items (+ j 1) env))))

(define (li-fields t fields j env)
  (if (<= j (len fields))
      (let ((f (get fields j)))
        (put! t (li-ev (get f 3) env) (li-ev (get f 4) env))
        (li-fields t fields (+ j 1) env))))

; A chunk {chunk, line, block}: its block, run as the main function's body.
(define (li-run chunk) (with-return (fn (ret) (li-block (get chunk 3) KIDS nil ret nil nil))))
