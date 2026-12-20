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

; Resolution and analysis extend the function registry. The declaration
; index is read-only once collection has finished.
(define FNS nil)
(define DECLS nil)

(define (bt-declarations) (get DECLS "rows"))
(define (declared group name) (get (get DECLS group) name))

(define (lookup sc name)
  (cond ((not sc) nil)
        ((= (get sc 1) name) (get sc 2))
        (else (lookup (get sc 3) name))))

(define (new-slot fi)
  (put! fi "nslots" (+ (get fi "nslots") 1))
  (get fi "nslots"))

; Whether symbol x occurs in any of t[i..].
(define (occurs-from? x t i)
  (and (<= i (len t))
       (let ((y (get t i)))
         (or (= y x) (and (pair? y) (occurs-from? x y 1)) (occurs-from? x t (+ i 1))))))

(define (rs e sc fi fp)
  (cond ((pair? e) (if (= (len e) 0) (bta-error "() is not an expression") (rs-form e sc fi fp)))
        ((sym? e) (rs-sym e sc))
        (else (list "const" e))))

(define (rs-sym e sc)
  (let ((slot (lookup sc e)))
    (cond ((= e "nil") (list "const" nil))
          ; The source name rides along for diagnostics (mix-bta.qc's violation reports).
          (slot (assoc (list "var" slot) "name" e))
          ((declared "constants" e) (list "glob" e))
          ((get FNS e) (bta-error (.. "a function as a value: " (form-text e))))
          (else (list "ext" e)))))

; A declared helper is an analysis boundary, even for a transparent body.
(define (rs-transparent? h)
  (and (not (declared "BT-SIGS" h)) (not (declared "MEMOIZED" h))
       (not (declared "STRUCTURAL" h))))

(define (rs-form e sc fi fp)
  (let ((h (get e 1)) (free (and (sym? (get e 1)) (not (lookup sc (get e 1))))))
    (cond ((and free (get RS-SPECIAL h)) ((get RS-SPECIAL h) e sc fi fp))
          ((and free (get FNS h))
           (let ((index (get (get FNS h) "projection")))
             (if (and index (= (len e) 2) (not (get FNS "get"))
                      (rs-transparent? h))
                 (rs-normalize-tuple-get
                   (list "prim" "get" (rs (get e 2) sc fi fp) (list "const" index)) fi)
                 (rs-args (list "call" h) e sc fi fp))))
          ((and free (get PRIMS h))
           (let ((term (rs-args (list "prim" h) e sc fi fp)))
             (if (= h "get") (rs-normalize-tuple-get term fi) term)))
          (else (rs-args (list "dcall" (rs h sc fi fp)) e sc fi fp)))))

; A forwarding constructor and primitive list have the same operand
; positions. Only bypass the call when the consumer proves nonescape.
(define (rs-tuple? term)
  (let ((tag (get term 1)) (h (get term 2)))
    (or (and (= tag "prim") (= h "list"))
        (and (= tag "call") (get (get FNS h) "tuple-constructor")
             (= (get (get FNS h) "nparams") (- (len term) 2))
             (not (get FNS "list")) (rs-transparent? h)))))

(define (rs-normalize-tuple-get e fi)
  (let ((tuple (get e 3)) (key (get e 4)))
    (if (and (= (get e 1) "prim") (= (get e 2) "get") (= (len e) 4)
             (pair? tuple) (rs-tuple? tuple)
             (pair? key) (= (get key 1) "const") (= (kind (get key 2)) "int")
             (> (get key 2) 0) (<= (get key 2) (- (len tuple) 2)))
        (let ((index (get key 2)))
          ; Keep a direct alias when the other fields are inert. Otherwise
          ; snapshot every operand in order, as for a named local tuple.
          (if (rs-tuple-drops-constant? tuple 3 (+ index 2))
              (get tuple (+ index 2))
              (rs-field-lets tuple 3 (list "var" (+ (get fi "nslots") index)) fi)))
        e)))

(define (rs-tuple-drops-constant? tuple i selected)
  (if (> i (len tuple)) #t
      (and (or (= i selected) (and (pair? (get tuple i)) (= (get (get tuple i) 1) "const")))
           (rs-tuple-drops-constant? tuple (+ i 1) selected))))

(define (rs-args out e sc fi fp) (rs-from out e 2 sc fi fp))

(define (rs-from out e i sc fi fp)
  (if (> i (len e)) out
      (rs-from (conj out (rs (get e i) sc fi fp)) e (+ i 1) sc fi fp)))

; The forms e[i..] as one term.
(define (rs-body e i sc fi fp)
  (cond ((> i (len e)) (list "const" nil))
        ((= i (len e)) (rs (get e i) sc fi fp))
        (else (rs-from (list "do") e i sc fi fp))))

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
                  (else (rs-local slot (rs init sc fi fp) (rs-let e (+ j 1) inner fi fp) fi))))))))

; Split a fresh local list only when every use projects an in-range field.
; Slots are unique within a resolved function, including nested closures.
; Speculate with the next slot numbers, committing them only on success.
(define (rs-local slot init body fi)
  (let ((last (get fi "nslots")))
    (let ((out (and (rs-tuple? init)
                    (rs-project body slot (- (len init) 2) last))))
      (if (and out (not (= out body)))
          (rs-field-lets init 3 out fi)
          (list "let" slot init body)))))

; Evaluate even unused operands, once and in their original order. A
; projection reads the snapshot rather than re-evaluating the operand.
(define (rs-field-lets init i body fi)
  (if (> i (len init)) body
      (let ((field (new-slot fi)))
        (list "let" field (get init i) (rs-field-lets init (+ i 1) body fi)))))

(define (rs-project e slot n last)
  (cond ((= (get e 1) "const") e)
        ((and (= (get e 1) "prim") (= (get e 2) "get") (= (len e) 4)
              (= (get (get e 3) 1) "var") (= (get (get e 3) 2) slot))
         (let ((key (get e 4)))
           (and (= (get key 1) "const") (= (kind (get key 2)) "int")
                (> (get key 2) 0) (<= (get key 2) n)
                (list "var" (+ last (get key 2))))))
        (else (rs-project-items e 2 slot n last))))

; Besides var, set, cell and escape forms can carry bare slot numbers.
; Reject any such reference. Numeric binder lists contain only fresh
; slots. Quoted data is opaque. Copy only changed paths.
(define (rs-project-items e i slot n last)
  (if (> i (len e)) e
      (let ((x (get e i)))
        (cond ((and (pair? x) (sym? (get x 1)))
               (let ((y (rs-project x slot n last)))
                 (and y (rs-project-items (if (= x y) e (assoc e i y)) (+ i 1) slot n last))))
              ((= x slot) nil)
              (else (rs-project-items e (+ i 1) slot n last))))))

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
  (bind-from names 1 sc fi (list) (table)))

(define (bind-from names i sc fi slots fp)
  (if (or (> i (len names)) (= (get names i) "..."))
      (list slots sc fp)
      (let ((slot (new-slot fi)))
        (bind-from names (+ i 1) (list (get names i) slot sc) fi (conj slots slot) (assoc fp slot #t)))))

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
  (let ((h (get e 2)) (slot (new-slot fi)) (fp2 (assoc (table) slot #t)))
    (list "for" slot (rs (get h 2) sc fi fp) (rs (get h 3) sc fi fp) (rs (if (= (len h) 4) (get h 4) 1) sc fi fp)
          (rs-body e 3 (list (get h 1) slot sc) fi fp2))))

; A view of a function's varargs: its subject form, over the vararg local, is the residual form h.
(define (rs-va-view h) (fn (e sc fi fp) (rs-from (list "vaview" h (local-slot (get e 2) sc)) e 3 sc fi fp)))
; A form whose first operand names a local (a cell, an escape): a computed one is let-bound first.
(define (on-local f)
  (fn (e sc fi fp)
    (if (sym? (get e 2))
        (f e sc fi fp)
        (rs (list "let" (list (list "local%" (get e 2))) (if (= (len e) 2) (list (get e 1) "local%") (list (get e 1) "local%" (get e 3)))) sc fi fp))))

(define RS-SPECIAL
  (record-of (list
    "quote" (fn (e sc fi fp) (list "const" (get e 2)))
    "if" rs-if
    "cond" (fn (e sc fi fp) (rs-cond e 2 sc fi fp))
    "and" (fn (e sc fi fp) (rs-logic "and" e 2 sc fi fp))
    "or" (fn (e sc fi fp) (rs-logic "or" e 2 sc fi fp))
    "do" (fn (e sc fi fp) (rs-body e 2 sc fi fp))
    "let" (fn (e sc fi fp) (rs-let e 1 sc fi fp))
    "set!" rs-set
    ; A residual loop may be specialized again. Keep its break in the loop, even
    ; when the test is static, just as for a subject written with with-break.
    "while" (fn (e sc fi fp)
      (list (if (occurs-from? "break" e 3) "loop" "while") (rs (get e 2) sc fi fp) (rs-body e 3 sc fi fp)))
    "break" (fn (e sc fi fp) (list "prim" "break"))
    "fn" rs-fn
    "fn-cells" rs-fn-cells
    "values-cells" rs-values-cells
    "forin-cells" rs-forin-cells
    "for" rs-for
    "at" (fn (e sc fi fp) (list "at" (rs (get e 2) sc fi fp) (rs (get e 3) sc fi fp)))
    "forin" rs-forin
    "let-values" rs-letv
    "call*" rs-call*
    "va-all" (rs-va-view "...")
    "va-count" (rs-va-view "nargs")
    "va-get" (rs-va-view "get-va")
    "va-rest" (rs-va-view "va-from")
    "cell" (fn (e sc fi fp) (bta-error "a cell is made only as a let binding"))
    "cell-get" (on-local (fn (e sc fi fp) (list "cget" (local-slot (get e 2) sc))))
    "cell-set!" (on-local (fn (e sc fi fp) (list "cset" (local-slot (get e 2) sc) (rs (get e 3) sc fi fp))))
    "with-return" (fn (e sc fi fp) (rs-escape "ret" e sc fi fp))
    "with-break" (fn (e sc fi fp) (rs-escape "brk" e sc fi fp))
    "with-goto" (fn (e sc fi fp) (rs-escape "jmp" e sc fi fp))
    "throw" (on-local (fn (e sc fi fp) (list "throw" (local-slot (get e 2) sc) (rs (get e 3) sc fi fp))))
    "global-get" (fn (e sc fi fp) (list "gget" (rs (get e 2) sc fi fp)))
    "global-set!" (fn (e sc fi fp) (list "gset" (rs (get e 2) sc fi fp) (rs (get e 3) sc fi fp))))))

; ---- the program ----

; A one-field accessor reads its only argument exactly once. Record
; the index, never a slot from the callee. Resolution still evaluates
; the actual argument and reads the field at the original call site.
(define (projection-index params f bi)
  (if (and (= (len params) 2) (= bi (len f)))
      (let ((arg (get params 2)) (body (get f bi)))
        (if (and (sym? arg) (not (= arg "get")) (not (= arg "nil"))
                 (pair? body) (= (len body) 3) (= (get body 1) "get")
                 (= (get body 2) arg) (= (kind (get body 3)) "int"))
            (get body 3)))))

; Match exactly (list p1 ... pn), in order and without shadowing.
(define (rs-tuple-constructor? params f bi)
  (let ((body (get f bi)))
    (and (= bi (len f)) (pair? body) (= (get body 1) "list")
         (= (len body) (len params)) (rs-forwarded-fields? params body 2))))

(define (rs-forwarded-fields? params body i)
  (if (> i (len params)) #t
      (let ((p (get params i)))
        (and (sym? p) (not (= p "list")) (not (= p "nil"))
             (= p (get body i)) (not (occurs-from? p params (+ i 1)))
             (rs-forwarded-fields? params body (+ i 1))))))

; The function info of a define whose parameters are params and body f[bi..].
(define (fn-info name params f bi)
  (record-of (list "name" name "params" params "form" f "bi" bi
                   "tuple-constructor" (rs-tuple-constructor? params f bi)
                   "projection" (or (projection-index params f bi) #f)
                   "nslots" (- (len params) 1) "nparams" (- (len params) 1)
                   "bt" (table) "dlv" (table)
                   "initializers" (table) "bounded" (table) "written" (table) "res" #f)))

; Fold definitions in source order before publishing either index. Keep
; function records separate from declarations because analysis adds variants.
(define (collect prog)
  (let ((empty (record-of (list "constants" (list) "STRUCTURAL" (list) "MEMOIZED" (list)
                                "BT-SIGS" (list) "rows" (list))))
        (indices (collect-from prog 1 (list) empty)))
    (set! FNS (get indices 1))
    (set! DECLS (get indices 2))))

(define (collect-from prog i functions decls)
  (if (> i (len prog)) (list functions decls)
      (let ((d (get prog i)))
        (if (and (pair? d) (= (get d 1) "define"))
            (let ((target (get d 2)) (x (get d 3)))
              (cond ((pair? target)
                     (let ((name (get target 1)))
                       (collect-from prog (+ i 1) (assoc functions name (fn-info name target d 3)) decls)))
                    ((fn-form? x)
                     (collect-from prog (+ i 1) (assoc functions target (fn-info target (prepend target (get x 2)) x 3)) decls))
                    (else (collect-from prog (+ i 1) functions (collect-constant decls target x)))))
            (collect-from prog (+ i 1) functions decls)))))

(define (collect-constant decls target x)
  (let ((next (assoc decls "constants" (assoc (get decls "constants") target #t))))
    (cond ((= target "STRUCTURAL") (assoc next target (add-structural (get x 2) 1 (get next target))))
          ((= target "MEMOIZED") (assoc next target (tags-from (get x 2) 1 (get next target))))
          ((= target "BT-SIGS") (add-sigs (get x 2) 1 next))
          (else next))))

; Lookup uses the last declaration. Retain every row for conflict checks.
(define (add-sigs rows i decls)
  (if (> i (len rows)) decls
      (let ((row (get rows i)) (index (assoc (get decls "BT-SIGS") (get row 1) row)))
        (add-sigs rows (+ i 1)
          (assoc (assoc decls "BT-SIGS" index) "rows" (conj (get decls "rows") row))))))

; A structural declaration can name the decreasing parameter explicitly.
(define (add-structural names i index)
  (if (> i (len names)) index
      (let ((n (get names i)))
        (add-structural names (+ i 1)
          (if (pair? n) (assoc index (get n 1) (get n 2)) (assoc index n #t))))))

; Top-level parameters occupy slots 1..n. As before only nested function
; parameters and multiple-value binders are candidates for stealing.
(define (parameter-scope target i sc)
  (if (> i (len target)) sc
      (parameter-scope target (+ i 1) (list (get target i) (- i 1) sc))))

(define (resolve-fn fi)
  (let ((target (get fi "params")) (sc (parameter-scope target 2 nil)))
    (let ((body (rs-body (get fi "form") (get fi "bi") sc fi (table))))
      (assoc fi "core" body))))
