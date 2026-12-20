;; legacy: mutates
; mix-resolve.qc (loaded after mix-spec.qc, whose helpers it uses): mix's subject programs as core terms. A subject program is QuenchCode source
; data: top-level (define (f params...) body...) functions and (define NAME e) constants; the
; constant STRUCTURAL lists the functions whose recursion descends a static structure, so their
; calls always unfold, and MEMOIZED the functions whose every call is memoized, so their body is
; residual once (user annotations, as JGS 1993 section 5.5 allows). The constant BT-SIGS declares
; each function's binding-time signature: (name S D ...), one S or D per parameter, S meaning the
; parameter must be static. mix-bta.qc checks the declarations against its analysis; it never
; enforces them.
;
; Resolution numbers every binding of a function with a slot and makes the core term:
;   ("const" v) ("var" slot) ("glob" name) ("ext" name) ("if" c t e) ("do" e...)
;   ("let" slot init body) ("set" slot e) ("while" c body) ("call" fname args...)
;   ("prim" op args...) ("fn" slots body vararg) ("dcall" f args...) ("and" a b) ("or" a b)
;   ("cell" slot init body name mut) ("steal" slot param-slot body name mut) ("cget" slot) ("cset" slot e)
;   ("esc" "ret"|"brk"|"jmp" slot body) ("throw" slot e) ("gget" name) ("gset" name e)
;   ("at" line e) ("loop" c body) ("for" slot start limit step body) ("forin" slots f s ctl body) ("letv" slots e body)
;   ("va" slot body) ("vaview" h slot args...) ("throw*" slot args...) ("fnc" slot params vararg body)
;   ("letvc" slot params e body) ("forinc" slot params f s ctl body)
; Beyond QuenchCode the subject language has cells ((let ((c (cell e))) ...), cell-get,
; cell-set!: a cell is a residual variable), escapes ((with-return (fn (k) ...)),
; (with-break (fn (k) (while ...))), (with-goto (fn (k) body...)), (throw k v)), globals by name (global-get, global-set!),
; the numeric loop (for (x start limit step) body...), method calls (method o name args...), and
; QuenchCode's multiple values: call*, list*, let-values, forin, and a function's varargs as
; (let ((va (call* va-pack (...)))) ...) read by (va-all va), (va-count va), (va-get va i) and
; (va-rest va i), all residual as themselves.

(define (bta-error msg) (fail (.. "mix bta: " msg)))

; A code form as text for an error message: a list as (a b ...), an atom as itself.
(define (form-text x)
  (cond ((= (kind x) "table") (.. "(" (form-items x 1) ")"))
        ((= (kind x) "string") x)
        ((or (= (kind x) "int") (= (kind x) "float")) (.. x))
        (else (kind x))))
(define (form-items x i)
  (cond ((> i (len x)) "")
        ((= i (len x)) (form-text (get x i)))
        (else (.. (form-text (get x i)) " " (form-items x (+ i 1))))))

(define (sym? t) (= (kind t) "string"))
(define (pair? t) (= (kind t) "table"))

; The primitives: their values depend only on their arguments, but put!, which writes. assoc
; makes a new table (a static map of static entries stays static).
(define PRIMS (tag-set '("+" "-" "*" "/" "//" "%" "^" "&" "|" "~" "<<" ">>" "=" "<" "<=" ">" ">="
                        "not" "len" "get" ".." "list" "table" "kind" "op-code" "put!" "assoc"
                        "stable" "stable-field" "method" "list*" "int+" "int-" "int*" "float/" "es-binop")))
(define N-ARY (tag-set '("list" "table")))

; The program being analyzed: function infos by name, constant names, structural functions.
(define FNS nil)
(define CONSTS nil)
(define STRUCT nil)
(define MEMOIZE nil)
; The declared binding-time signatures by function name, and in program order.
(define SIGS nil)
(define SIG-LIST nil)

(define (lookup sc name)
  (cond ((not sc) nil)
        ((= (get sc 1) name) (get sc 2))
        (else (lookup (get sc 3) name))))

(define (new-slot fi)
  (put! fi "nslots" (+ (get fi "nslots") 1))
  (get fi "nslots"))

; Whether symbol x occurs in any of t[i..].
(define (occurs-from? x t i)
  (let ((hit #f))
    (while (and (not hit) (<= i (len t)))
      (let ((y (get t i)))
        (set! hit (or (= y x) (and (pair? y) (occurs-from? x y 1)))))
      (set! i (+ i 1)))
    hit))

(define (rs e sc fi fp)
  (cond ((pair? e) (if (= (len e) 0) (bta-error "() is not an expression") (rs-form e sc fi fp)))
        ((sym? e) (rs-sym e sc))
        (else (list "const" e))))

(define (rs-sym e sc)
  (let ((slot (lookup sc e)))
    (cond ((= e "nil") (list "const" nil))
          ; The source name rides along for diagnostics (mix-bta.qc's violation reports).
          (slot (let ((v (list "var" slot))) (put! v "name" e) v))
          ((get CONSTS e) (list "glob" e))
          ((get FNS e) (bta-error (.. "a function as a value: " (form-text e))))
          (else (list "ext" e)))))

(define (rs-form e sc fi fp)
  (let ((h (get e 1)) (free (and (sym? (get e 1)) (not (lookup sc (get e 1))))))
    (cond ((and free (get RS-SPECIAL h)) ((get RS-SPECIAL h) e sc fi fp))
          ((and free (get FNS h))
           (if (not (get (get fi "callset") h))
               (do (put! (get fi "callset") h #t)
                   (push (get fi "calls") h)))
           (rs-args (list "call" h) e sc fi fp))
          ((and free (get PRIMS h)) (rs-args (list "prim" h) e sc fi fp))
          (else (rs-args (list "dcall" (rs h sc fi fp)) e sc fi fp)))))

(define (rs-args out e sc fi fp) (rs-from out e 2 sc fi fp))

(define (rs-from out e i sc fi fp)
  (while (<= i (len e))
    (push out (rs (get e i) sc fi fp))
    (set! i (+ i 1)))
  out)

; The forms e[i..] as one term.
(define (rs-body e i sc fi fp)
  (cond ((> i (len e)) (list "const" nil))
        ((= i (len e)) (rs (get e i) sc fi fp))
        (else (let ((out (list "do")))
                (while (<= i (len e))
                  (push out (rs (get e i) sc fi fp))
                  (set! i (+ i 1)))
                out))))

(define (rs-if e sc fi fp)
  (list "if" (rs (get e 2) sc fi fp) (rs (get e 3) sc fi fp)
        (if (> (len e) 3) (rs (get e 4) sc fi fp) (list "const" nil))))

(define (rs-cond e i sc fi fp)
  (if (> i (len e))
      (list "const" nil)
      (let ((clause (get e i)))
        (cond ((= (get clause 1) "else") (rs-body clause 2 sc fi fp))
              ((= (len clause) 1) (list "or" (rs (get clause 1) sc fi fp) (rs-cond e (+ i 1) sc fi fp)))
              (else (list "if" (rs (get clause 1) sc fi fp) (rs-body clause 2 sc fi fp)
                          (rs-cond e (+ i 1) sc fi fp)))))))

; (and a b c) as ("and" a ("and" b c)); (and) is #t, (or) #f.
(define (rs-logic op e i sc fi fp)
  (cond ((> i (len e)) (list "const" (= op "and")))
        ((= i (len e)) (rs (get e i) sc fi fp))
        (else (list op (rs (get e i) sc fi fp) (rs-logic op e (+ i 1) sc fi fp)))))

; (cell e), (cell e name) or (cell e name mut): name, a static string, names the residual variable
; for messages; mut, static, says whether anything assigns the cell (#t when left out).
(define (cell-form? x) (and (pair? x) (= (get x 1) "cell") (>= (len x) 2) (<= (len x) 4)))
(define (fn-form? x) (and (pair? x) (= (get x 1) "fn")))
(define (va-form? x) (and (pair? x) (= (get x 1) "call*") (= (get x 2) "va-pack")))

; Binding j of the let form e, and the rest of it in the scope that binding makes.
(define (rs-let e j sc fi fp)
  (let ((bs (get e 2)))
    (if (> j (len bs))
        (rs-body e 3 sc fi fp)
        (let ((name (get (get bs j) 1)) (init (get (get bs j) 2)) (slot (new-slot fi)))
          (let ((inner (list name slot sc)))
            (cond ((cell-form? init) (rs-cell e j slot init sc inner fi fp))
                  ((va-form? init) (list "va" slot (rs-let e (+ j 1) inner fi fp)))
                  ((fn-form? init) (list "let" slot (rs init inner fi fp) (rs-let e (+ j 1) inner fi fp)))
                  (else (list "let" slot (rs init sc fi fp) (rs-let e (+ j 1) inner fi fp)))))))))

; A cell over a parameter of the nearest fn that nothing after reads takes the parameter's
; variable over; any other cell is a new variable.
(define (rs-cell e j slot init sc inner fi fp)
  (let ((x (get init 2)) (name (rs (get init 3) sc fi fp))
        (mut (if (= (len init) 4) (rs (get init 4) sc fi fp) (list "const" #t))))
    (let ((from (and (sym? x) (lookup sc x))))
      (if (and from (get fp from) (not (occurs-from? x (get e 2) (+ j 1))) (not (occurs-from? x e 3)))
          (list "steal" slot from (rs-let e (+ j 1) inner fi fp) name mut)
          (list "cell" slot (rs x sc fi fp) (rs-let e (+ j 1) inner fi fp) name mut)))))

(define (local-slot x sc)
  (or (and (sym? x) (lookup sc x)) (bta-error (.. "not a local: " (form-text x)))))

; (fn (params...) body...): fi gets the parameters' slots; they are the steal candidates inside.
(define (rs-fn e sc fi fp)
  (let ((b (bind-names (get e 2) sc fi)))
    (list "fn" (get b 1) (rs-body e 3 (get b 2) fi (get b 3)) (vararg? (get e 2)))))

; (fn-cells params va (fn (cs) body...)): a function whose parameters the static list (name mut
; rest) `params` names, each a cell, and its varargs when va; cs the list of the cells.
(define (rs-fn-cells e sc fi fp)
  (let ((lam (get e 4)) (slot (new-slot fi)))
    (list "fnc" slot (rs (get e 2) sc fi fp) (get e 3) (rs-cells-body lam slot sc fi))))

; (values-cells params (fn () e) (fn (cs) body...)): e's values bound to the parameters, each a
; cell; (forin-cells params f s ctl (fn (cs) body...)): the generic for, its variables cells.
(define (rs-values-cells e sc fi fp)
  (let ((slot (new-slot fi)))
    (list "letvc" slot (rs (get e 2) sc fi fp) (rs (get (get e 3) 3) sc fi fp) (rs-cells-body (get e 4) slot sc fi))))

(define (rs-forin-cells e sc fi fp)
  (let ((slot (new-slot fi)))
    (list "forinc" slot (rs (get e 2) sc fi fp) (rs (get e 3) sc fi fp) (rs (get e 4) sc fi fp) (rs (get e 5) sc fi fp)
          (rs-cells-body (get e 6) slot sc fi))))

; The body of (fn (cs) body...), cs at `slot`.
(define (rs-cells-body lam slot sc fi) (rs-body lam 3 (list (get (get lam 2) 1) slot sc) fi (table)))

; Whether parameters end in `...`, which takes no slot.
(define (vararg? names) (and (> (len names) 0) (= (get names (len names)) "...")))

; New slots for `names`: (slots, the scope they extend, them as steal candidates).
(define (bind-names names sc fi)
  (let ((slots (table)) (inner sc) (fp (table)) (i 1))
    (while (and (<= i (len names)) (not (= (get names i) "...")))
      (let ((s (new-slot fi)))
        (push slots s)
        (put! fp s #t)
        (set! inner (list (get names i) s inner)))
      (set! i (+ i 1)))
    (list slots inner fp)))

; (let-values ((names...) e) body...) and (forin (names...) (f s ctl) body...): the names are
; steal candidates in the body, as parameters are.
(define (rs-letv e sc fi fp)
  (let ((h (get e 2)))
    (let ((b (bind-names (get h 1) sc fi)))
      (list "letv" (get b 1) (rs (get h 2) sc fi fp) (rs-body e 3 (get b 2) fi (get b 3))))))

(define (rs-forin e sc fi fp)
  (let ((b (bind-names (get e 2) sc fi)) (t (get e 3)))
    (list "forin" (get b 1) (rs (get t 1) sc fi fp) (rs (get t 2) sc fi fp) (rs (get t 3) sc fi fp)
          (rs-body e 4 (get b 2) fi (get b 3)))))

; (call* f args...): a call passing all values of its last operand; to `throw`, a return of them.
(define (rs-call* e sc fi fp)
  (if (= (get e 2) "throw")
      (rs-from (list "throw*" (local-slot (get e 3) sc)) e 4 sc fi fp)
      (rs-args (list "prim" "call*") e sc fi fp)))

(define (rs-escape kind e sc fi fp)
  (let ((f (get e 2)))
    (if (not (and (fn-form? f) (= (len (get f 2)) 1))) (bta-error "an escape takes (fn (k) body...)"))
    (let ((slot (new-slot fi)))
      (list "esc" kind slot (loop-body (rs-body f 3 (list (get (get f 2) 1) slot sc) fi fp))))))

; A while a break escape encloses is a loop of the residual program whatever its test: ("loop" c body).
(define (loop-body b) (if (= (get b 1) "while") (list "loop" (get b 2) (get b 3)) b))

; (set! x e): a local's set, or a global's by its name.
(define (rs-set e sc fi fp)
  (let ((slot (lookup sc (get e 2))))
    (if slot
        (list "set" slot (rs (get e 3) sc fi fp))
        (list "gset" (list "const" (get e 2)) (rs (get e 3) sc fi fp)))))

; (for (x start limit step) body...): x a new local, a steal candidate in the body as a parameter
; is in a function's.
(define (rs-for e sc fi fp)
  (let ((h (get e 2)) (slot (new-slot fi)) (fp2 (table)))
    (put! fp2 slot #t)
    (list "for" slot (rs (get h 2) sc fi fp) (rs (get h 3) sc fi fp) (rs (if (= (len h) 4) (get h 4) 1) sc fi fp)
          (rs-body e 3 (list (get h 1) slot sc) fi fp2))))

(define RS-SPECIAL (table))
(put! RS-SPECIAL "quote" (fn (e sc fi fp) (list "const" (get e 2))))
(put! RS-SPECIAL "if" rs-if)
(put! RS-SPECIAL "cond" (fn (e sc fi fp) (rs-cond e 2 sc fi fp)))
(put! RS-SPECIAL "and" (fn (e sc fi fp) (rs-logic "and" e 2 sc fi fp)))
(put! RS-SPECIAL "or" (fn (e sc fi fp) (rs-logic "or" e 2 sc fi fp)))
(put! RS-SPECIAL "do" (fn (e sc fi fp) (rs-body e 2 sc fi fp)))
(put! RS-SPECIAL "let" (fn (e sc fi fp) (rs-let e 1 sc fi fp)))
(put! RS-SPECIAL "set!" rs-set)
; A residual loop may be specialized again. Keep its break in the loop, even
; when the test is static, just as for a subject written with with-break.
(put! RS-SPECIAL "while" (fn (e sc fi fp)
  (list (if (occurs-from? "break" e 3) "loop" "while") (rs (get e 2) sc fi fp) (rs-body e 3 sc fi fp))))
(put! RS-SPECIAL "break" (fn (e sc fi fp) (list "prim" "break")))
(put! RS-SPECIAL "fn" rs-fn)
(put! RS-SPECIAL "fn-cells" rs-fn-cells)
(put! RS-SPECIAL "values-cells" rs-values-cells)
(put! RS-SPECIAL "forin-cells" rs-forin-cells)
(put! RS-SPECIAL "for" rs-for)
(put! RS-SPECIAL "at" (fn (e sc fi fp) (list "at" (rs (get e 2) sc fi fp) (rs (get e 3) sc fi fp))))
(put! RS-SPECIAL "forin" rs-forin)
(put! RS-SPECIAL "let-values" rs-letv)
(put! RS-SPECIAL "call*" rs-call*)
; A view of a function's varargs: its subject form, over the vararg local, is the residual form h.
(define (rs-va-view h) (fn (e sc fi fp) (rs-from (list "vaview" h (local-slot (get e 2) sc)) e 3 sc fi fp)))
(put! RS-SPECIAL "va-all" (rs-va-view "..."))
(put! RS-SPECIAL "va-count" (rs-va-view "nargs"))
(put! RS-SPECIAL "va-get" (rs-va-view "get-va"))
(put! RS-SPECIAL "va-rest" (rs-va-view "va-from"))
(put! RS-SPECIAL "cell" (fn (e sc fi fp) (bta-error "a cell is made only as a let binding")))
; A form whose first operand names a local (a cell, an escape): a computed one is let-bound first.
(define (on-local f)
  (fn (e sc fi fp)
    (if (sym? (get e 2))
        (f e sc fi fp)
        (rs (list "let" (list (list "local%" (get e 2))) (if (= (len e) 2) (list (get e 1) "local%") (list (get e 1) "local%" (get e 3)))) sc fi fp))))
(put! RS-SPECIAL "cell-get" (on-local (fn (e sc fi fp) (list "cget" (local-slot (get e 2) sc)))))
(put! RS-SPECIAL "cell-set!" (on-local (fn (e sc fi fp) (list "cset" (local-slot (get e 2) sc) (rs (get e 3) sc fi fp)))))
(put! RS-SPECIAL "with-return" (fn (e sc fi fp) (rs-escape "ret" e sc fi fp)))
(put! RS-SPECIAL "with-break" (fn (e sc fi fp) (rs-escape "brk" e sc fi fp)))
(put! RS-SPECIAL "with-goto" (fn (e sc fi fp) (rs-escape "jmp" e sc fi fp)))
(put! RS-SPECIAL "throw" (on-local (fn (e sc fi fp) (list "throw" (local-slot (get e 2) sc) (rs (get e 3) sc fi fp)))))
(put! RS-SPECIAL "global-get" (fn (e sc fi fp) (list "gget" (rs (get e 2) sc fi fp))))
(put! RS-SPECIAL "global-set!" (fn (e sc fi fp) (list "gset" (rs (get e 2) sc fi fp) (rs (get e 3) sc fi fp))))

; ---- the program ----

; The function info of a define whose parameters are params and body f[bi..].
(define (fn-info name params f bi)
  (let ((fi (table)))
    (put! fi "name" name)
    (put! fi "params" params)
    (put! fi "form" f)
    (put! fi "bi" bi)
    (put! fi "nslots" 0)
    (put! fi "calls" (table))
    (put! fi "callset" (table))
    (put! fi "bt" (table))
    (put! fi "dlv" (table))
    (put! fi "assigned" (table))
    (put! fi "bounded" (table))
    (put! fi "written" (table))
    (put! fi "res" #f)
    fi))

; Collects the program's functions and constants into FNS, CONSTS, STRUCT, MEMOIZE and SIGS.
(define (collect prog)
  (set! FNS (table))
  (set! CONSTS (table))
  (set! STRUCT (table))
  (set! MEMOIZE (table))
  (set! SIGS (table))
  (set! SIG-LIST (list))
  (collect-from prog 1))

; The definitions of prog[i..].
(define (collect-from prog i)
  (while (<= i (len prog))
    (let ((d (get prog i)))
      (if (and (pair? d) (= (get d 1) "define")) (collect-define d)))
    (set! i (+ i 1))))

(define (collect-define d)
  (let ((target (get d 2)) (x (get d 3)))
    (cond ((pair? target) (put! FNS (get target 1) (fn-info (get target 1) target d 3)))
          ((fn-form? x) (put! FNS target (fn-info target (prepend target (get x 2)) x 3)))
          (else (put! CONSTS target #t)
                (cond ((= target "STRUCTURAL") (add-names STRUCT (get x 2)))
                      ((= target "MEMOIZED") (add-names MEMOIZE (get x 2)))
                      ((= target "BT-SIGS") (add-sigs (get x 2))))))))

; BT-SIGS' rows: each function's name, then its parameters' binding times, in program order.
(define (add-sigs rows)
  (let ((i 1))
    (while (<= i (len rows))
      (put! SIGS (get (get rows i) 1) (get rows i))
      (push SIG-LIST (get rows i))
      (set! i (+ i 1)))))

; STRUCTURAL and MEMOIZED may be defined by each part of a program: the parts' lists add up.
(define (add-names t names)
  (let ((i 1))
    (while (<= i (len names))
      ; A structural declaration may identify the decreasing parameter:
      ; (name position). Other parameters can be dynamic even when walked.
      (let ((n (get names i)))
        (if (and (= t STRUCT) (pair? n))
            (put! t (get n 1) (get n 2))
            (put! t n #t)))
      (set! i (+ i 1)))))

; Resolves function fi: its parameters are slots 1..n.
(define (resolve-fn fi)
  (let ((target (get fi "params")) (sc nil) (i 2))
    (while (<= i (len target))
      (set! sc (list (get target i) (new-slot fi) sc))
      (set! i (+ i 1)))
    (put! fi "nparams" (- (len target) 1))
    (put! fi "core" (rs-body (get fi "form") (get fi "bi") sc fi (table)))))
