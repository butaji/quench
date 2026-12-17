; The online partial evaluator, written in the DSL (decision 14): it specializes a term to
; what is known and leaves a residual term that the same evaluator runs.
;
; A PE value is one of
;   (s v)                 static: the value v is known now
;   (d x ty)              dynamic: residual variable x, whose type fact is ty
;   (c params body env)   a closure made during specialization; env maps names to PE values
;   (l pvs)               a partially static list: its length is known, its items are PE values
;                         (argument and result lists, tagged records such as (lua-table addr))
; Residual code is built by let-insertion: every dynamic operation is named and appended to
; the current block (a cell holding its bindings, newest first), so effects keep their order.
; Type facts on residual variables are asserted into the fact registry (`type` lattice), so
; printers read them from the one home of facts.
;
; Termination (decision 21): calls unfold until the same closure is already being unfolded;
; then the call is generalized (statics that differ become dynamic) and becomes a call to a
; memoized residual function. A global unfold budget bounds the rest.

(lattice! 'type 'int 'num) (lattice! 'type 'f64 'num) (lattice! 'type 'num 'any)
(lattice! 'type 'bool 'any) (lattice! 'type 'bytes 'any) (lattice! 'type 'sym 'any)
(lattice! 'type 'list 'any)

; ---- PE state: one cell of named slots ------------------------------------------------
(define pe-state (alloc 7))   ; 0 gensym counter, 1 residual defs, 2 memo, 3 unfold budget,
                              ; 4 origins: (name callee) per residual fn, read by QUENCH_TRACE,
                              ; 5 installs: (addr index residual) per stored closure, for the library cache,
                              ; 6 library reads: (cell index) of the library's residual, which the installs scan
; The gensym counter is never reset, so residual names stay unique across programs.
(store! pe-state 0 0)
(define pe-reset! (fn (budget)
  (do (store! pe-state 1 ()) (store! pe-state 2 ()) (store! pe-state 4 ()) (store! pe-state 5 ()) (store! pe-state 6 ())
      (store! pe-state 3 budget))))
(define pe-gensym (fn (prefix)
  (let ((n (load pe-state 0)))
    (do (store! pe-state 0 (+ n 1))
        (bytes->sym (bytes-concat prefix (num->bytes n)))))))

; Whether the term t contains the symbol x.
(define pe-mentions? (fn (t x)
  (if (eq t x) true (if (and (list? t) (not (nil? t))) (any? (fn (s) (pe-mentions? s x)) t) false))))

; ---- PE values --------------------------------------------------------------------------
(define pe-s (fn (v) (list 's v)))
(define pe-d (fn (x ty) (list 'd x ty)))
(define pe-kind (fn (pv) (item pv 0)))
(define pe-static? (fn (pv) (eq (pe-kind pv) 's)))
(define pe-dynamic? (fn (pv) (eq (pe-kind pv) 'd)))
(define pe-closure? (fn (pv) (eq (pe-kind pv) 'c)))
(define pe-plist? (fn (pv) (eq (pe-kind pv) 'l)))
(define pe-items (fn (pv) (item pv 1)))
; The items of a list-valued PE value, or () when it is not a known-length list.
(define pe-as-items (fn (pv)
  (if (pe-plist? pv) (pe-items pv)
  (if (and (pe-static? pv) (list? (pe-value pv))) (map pe-s (pe-value pv))
  ()))))
(define pe-known-list? (fn (pv) (or (pe-plist? pv) (and (pe-static? pv) (list? (pe-value pv))))))
(define pe-value (fn (pv) (item pv 1)))

(define pe-type-of-value (fn (v)
  (if (int? v) 'int
  (if (f64? v) 'f64
  (if (bytes? v) 'bytes
  (if (or (eq v true) (eq v false)) 'bool
  (if (sym? v) 'sym 'list)))))))
(define pe-type (fn (pv)
  (if (pe-static? pv) (pe-type-of-value (pe-value pv))
  (if (pe-plist? pv) 'list
  (if (pe-dynamic? pv) (item pv 2) 'list)))))
(define pe-join (fn (a b) (join 'type a b)))

; ---- blocks and let-insertion -----------------------------------------------------------
; A block holds its bindings (slot 0, newest first) and the memory it knows (slot 1): an alist
; from (cell-var slot) to the PE value last stored or loaded there. Memory knowledge is a fact
; about the residual code so far, so it is dropped where the code may write memory (see
; pe-memory-after!). A dynamic cell of known length keeps it on its value: (d x ty n).
; Slot 3 memoizes the tag tests emitted in the block: ((name subject) result-var). A tag test
; reads a variable whose value never changes, so the memo stays valid for the whole block.
(define pe-block (fn () (let ((b (alloc 4))) (do (store! b 0 ()) (store! b 1 ()) (store! b 2 ()) (store! b 3 ()) b))))
(define pe-emit (fn (blk expr ty)
  (let ((x (pe-gensym "v")))
    (do (store! blk 0 (cons (list x expr) (load blk 0)))
        (pe-memory-after! blk expr)
        (assert! x 'type ty)
        (pe-d x ty)))))
(define pe-reverse (fn (xs) (fold (fn (acc x) (cons x acc)) () xs)))
(define pe-close (fn (blk result)
  (let ((bindings (pe-reverse (load blk 0))))
    (if (nil? bindings) result (list 'let bindings result)))))

; ---- memory: what a block knows of the cells it touches -------------------------------------
; Slot 1 holds ((cell slot) pv): the value last stored or loaded at a slot. A write to slot j
; forgets the entries for slot j in every cell, since two names may be one cell; a call or
; any other code that may write forgets them all. Reads, allocations and pure rows keep them.
; Slot 2 holds (cell written-slots contents) for a fresh cell: allocated in this block and not
; escaped, so only this block reaches it by name. An unwritten slot of a fresh cell holds nil
; (cells start nil). Its contents are the fresh cells stored into it: they stay fresh while it
; does, and escape with it, or when a residual load may read them back. Control forms (if,
; reset, shift) forget both: their arms may write any cell they can name.
(define pe-keeps-memory? (fn (expr)
  (let ((info (if (sym? (first expr)) (prim-info (first expr)) ())))
    (if (nil? info) false (any? (fn (e) (eq e (item info 2))) '(pure alloc read))))))
(define pe-without (fn (key alist)
  (fold (fn (acc e) (if (eq (item e 0) key) acc (cons e acc))) () alist)))
(define pe-forget-slot (fn (blk j)
  (store! blk 1 (fold (fn (acc e) (if (eq (item (item e 0) 1) j) acc (cons e acc))) () (load blk 1)))))
(define pe-fresh (fn (blk x) (assoc x (load blk 2))))
(define pe-fresh-written? (fn (blk x j)
  (any? (fn (w) (eq w j)) (item (pe-fresh blk x) 1))))
(define pe-fresh-put! (fn (blk x written contents)
  (store! blk 2 (cons (list x written contents) (pe-without x (load blk 2))))))
(define pe-note-write! (fn (blk x j)
  (let ((f (pe-fresh blk x)))
    (if (nil? f) () (pe-fresh-put! blk x (cons j (item f 1)) (item f 2))))))
(define pe-note-content! (fn (blk x y)
  (let ((f (pe-fresh blk x)))
    (pe-fresh-put! blk x (item f 1) (cons y (item f 2))))))
(define pe-escape-var! (fn (blk x)
  (let ((f (pe-fresh blk x)))
    (if (nil? f) ()
      (do (store! blk 2 (pe-without x (load blk 2)))
          (map (fn (y) (pe-escape-var! blk y)) (item f 2)))))))
; A residual load from a fresh cell may read back any cell stored into it.
(define pe-escape-contents! (fn (blk x)
  (let ((f (pe-fresh blk x)))
    (if (nil? f) () (map (fn (y) (pe-escape-var! blk y)) (item f 2))))))
; A dynamic value that reaches residual code escapes. The type of a cell is int, so any name.
(define pe-escape! (fn (blk pv)
  (if (pe-dynamic? pv) (pe-escape-var! blk (item pv 1)) ())))
(define pe-memory-after! (fn (blk expr)
  (let ((h (first expr)))
    (if (any? (fn (f) (eq f h)) '(if reset shift)) (do (store! blk 1 ()) (store! blk 2 ()))
    (if (pe-keeps-memory? expr) ()
    (if (and (eq h 'store!) (int? (item expr 2)))
      (do (pe-forget-slot blk (item expr 2)) (pe-note-write! blk (item expr 1) (item expr 2)))
    (if (eq h 'store!) (do (store! blk 1 ()) (store! blk 2 ()))
      (store! blk 1 ()))))))))
(define pe-mem-key (fn (cell i) (list (item cell 1) (pe-value i))))
(define pe-remember! (fn (blk cell i pv)
  (if (or (pe-dynamic? pv) (and (pe-static? pv) (not (fn? (pe-value pv)))))
    (store! blk 1 (cons (list (pe-mem-key cell i) pv) (load blk 1)))
    ())))
(define pe-slot-arg? (fn (args n)
  (and (eq (len args) n) (and (pe-dynamic? (first args)) (pe-static-int? (item args 1))))))
; Memory primitives: a list holding the result, or () for the rest.
(define pe-memory (fn (name args blk)
  (if (and (eq name 'load) (pe-slot-arg? args 2)) (list (pe-load blk (first args) (item args 1)))
  (if (and (eq name 'store!) (pe-slot-arg? args 3)) (list (pe-store blk (first args) (item args 1) (item args 2)))
  (if (and (eq name 'cell-len) (pe-dynamic? (first args))) (list (pe-cell-len blk (first args)))
  (if (eq name 'alloc) (list (pe-new-cell! blk (pe-prim-row name args blk) args))
  (if (and (eq name 'eq) (pe-fresh-nil-test? blk args)) (list (pe-s false))
  ())))))))
; A fresh cell is an address, never nil: comparing it with nil is false.
(define pe-fresh-nil-test? (fn (blk args)
  (and (eq (len args) 2)
    (let ((a (first args)) (b (item args 1)))
      (or (and (pe-dynamic? a) (and (pe-fresh blk (item a 1)) (and (pe-static? b) (nil? (pe-value b)))))
          (and (pe-dynamic? b) (and (pe-fresh blk (item b 1)) (and (pe-static? a) (nil? (pe-value a))))))))))
(define pe-cell-len (fn (blk cell)
  (if (eq (len cell) 4) (pe-s (item cell 3))
    (pe-emit blk (list 'cell-len (item cell 1)) 'int))))
(define pe-new-cell! (fn (blk pv args)
  (let ((sized (if (pe-static-int? (first args)) (append1 pv (pe-value (first args))) pv)))
    (do (pe-fresh-put! blk (item pv 1) () ()) sized))))
(define pe-load (fn (blk cell i)
  (let ((hit (assoc (pe-mem-key cell i) (load blk 1))))
    (if (not (nil? hit)) (item hit 1)
    (if (and (pe-fresh blk (item cell 1)) (not (pe-fresh-written? blk (item cell 1) (pe-value i)))) (pe-s ())
      (let ((pv (do (pe-escape-contents! blk (item cell 1))
                    (pe-emit blk (list 'load (item cell 1) (pe-value i)) 'any))))
        (do (pe-remember! blk cell i pv) pv)))))))
; Storing a fresh cell into a fresh cell keeps it fresh (it is a content); anything else escapes.
(define pe-store (fn (blk cell i v)
  (let ((into (and (pe-dynamic? v) (and (pe-fresh blk (item cell 1)) (pe-fresh blk (item v 1))))))
    (let ((val (if into (item v 1) (pe-residual v blk))))
      (let ((pv (pe-emit blk (list 'store! (item cell 1) (pe-value i) val) 'any)))
        (do (if into (pe-note-content! blk (item cell 1) (item v 1)) ())
            (pe-remember! blk cell i v) pv))))))

; ---- residual expressions of PE values --------------------------------------------------
(define pe-quote (fn (v)
  (if (or (int? v) (f64? v) (bytes? v) (eq v true) (eq v false)) v (list 'quote v))))
(define pe-closure-term? (fn (v) (and (fn? v) (eq (item v 0) 'closure))))
; A kernel closure that escapes into residual code is lifted like any closure.
(define pe-lift-static (fn (v blk) (pe-lift (list 'c (item v 1) (item v 2) (pe-env-of (item v 3))) blk)))
(define pe-residual (fn (pv blk)
  (if (pe-static? pv) (if (pe-closure-term? (pe-value pv)) (pe-lift-static (pe-value pv) blk) (pe-quote (pe-value pv)))
  (if (pe-dynamic? pv) (do (pe-escape! blk pv) (item pv 1))
  (if (pe-plist? pv) (cons 'list (map (fn (x) (pe-residual x blk)) (pe-items pv)))
  (pe-lift pv blk))))))

; A closure that escapes into residual code becomes a residual fn whose parameters are dynamic.
(define pe-lift (fn (pv blk)
  (let ((params (item pv 1)) (body (item pv 2)) (env (item pv 3))
        (names (pe-lift-names params))
        (escaped (map (fn (v) (pe-escape-var! blk v)) (fold (fn (acc b) (concat acc (pe-dyns (item b 1)))) () env)))
        (inner (pe-block))
        (env2 (pe-bind-all (pe-formals params) (pe-lift-values params names) env))
        (result (pe body env2 inner)))
    (list 'fn names (pe-close inner (pe-residual result inner))))))
; A variadic closure lifts to a residual fn whose one parameter receives the list of arguments.
(define pe-lift-names (fn (params)
  (if (sym? params) (pe-gensym "p") (map (fn (p) (pe-gensym "p")) params))))
(define pe-lift-values (fn (params names)
  (if (sym? params) (list (pe-d names 'list)) (map (fn (n) (pe-d n 'any)) names))))

; A variadic closure's parameter list is one formal, bound to the list of all its arguments:
; pe-formals gives the formals to bind, and pe-pack packs a call's arguments to match them.
(define pe-formals (fn (params) (if (sym? params) (list params) params)))
(define pe-pack (fn (params args) (if (sym? params) (list (pe-make-list args)) args)))

(define pe-bind-all (fn (names pvs env)
  (if (nil? names) env
    (pe-bind-all (rest names) (rest pvs) (cons (list (first names) (first pvs)) env)))))

; ---- the specializer --------------------------------------------------------------------
(define pe (fn (e env blk)
  (if (sym? e) (pe-var e env)
  (if (not (list? e)) (pe-s e)
  (if (nil? e) (pe-s e)
  (pe-form (first e) e env blk))))))

(define pe-var (fn (name env)
  (let ((bound (assoc name env)))
    (if (not (nil? bound)) (item bound 1)
    (if (or (eq name 'true) (eq name 'false)) (pe-s name)
    (let ((g (global name)))
      (if (not (nil? g)) (pe-s (first g))
      (pe-s (list 'prim name)))))))))

(define pe-form (fn (head e env blk)
  (if (eq head 'quote) (pe-s (item e 1))
  (if (eq head 'if) (pe-if e env blk)
  (if (eq head 'fn) (pe-closure-of (item e 1) (pe-body (slice e 2 (len e))) env)
  (if (eq head 'let) (pe-let (item e 1) (pe-body (slice e 2 (len e))) env blk)
  (if (eq head 'do) (pe-do (rest e) env blk)
  (if (eq head 'reset) (pe-reset (pe-body (rest e)) env blk)
  (if (eq head 'shift) (pe-shift (item e 1) (pe-body (slice e 2 (len e))) env blk)
  (if (eq head 'define) (pe-define e env blk)
  (pe-app e env blk)))))))))))

; A closure keeps only the environment its body names: the rest would become parameters of
; every residual function the closure is passed to.
(define pe-closure-of (fn (params body env) (list 'c params body (pe-restrict env body))))
(define pe-restrict (fn (env body)
  (if (nil? env) ()
    (let ((rest-env (pe-restrict (rest env) body)))
      (if (pe-mentions? body (item (first env) 0)) (cons (first env) rest-env) rest-env)))))
(define pe-body (fn (forms) (if (eq (len forms) 1) (first forms) (cons 'do forms))))

(define pe-do (fn (forms env blk)
  (if (nil? forms) (pe-s ())
    (fold (fn (last f) (pe f env blk)) (pe-s ()) forms))))

(define pe-let (fn (bindings body env blk)
  (if (nil? bindings) (pe body env blk)
    (let ((b (first bindings)) (pv (pe (item b 1) env blk)))
      (pe-let (rest bindings) body (cons (list (item b 0) pv) env) blk)))))

(define pe-define (fn (e env blk)
  (let ((pv (pe (item e 2) env blk)))
    (pe-emit blk (list 'define (item e 1) (pe-residual pv blk)) 'any))))

; ---- branches: a static test picks one; a type test refines its variable ----------------
(define pe-type-tests '((int? int) (f64? f64) (bytes? bytes) (sym? sym) (list? list)))
(define pe-refine (fn (c env)
  (if (and (list? c) (and (eq (len c) 2) (sym? (item c 1))))
    (let ((test (assoc (item c 0) pe-type-tests)) (bound (assoc (item c 1) env)))
      (if (and (not (nil? test)) (and (not (nil? bound)) (pe-dynamic? (item bound 1))))
        (cons (list (item c 1) (pe-d (item (item bound 1) 1) (item test 1))) env)
        env))
    env)))

; The then-arm of a test on a variable sees the subject with the tested type: its own tests fold.
(define pe-refine-tag (fn (blk pc env)
  (let ((key (fold (fn (acc e) (if (eq (item e 1) (item pc 1)) (item e 0) acc)) () (load blk 3))))
    (if (or (nil? key) (not (pe-dynamic? pc))) env
      (pe-retype env (item key 1) (item (assoc (first key) pe-type-tests) 1))))))
(define pe-retype (fn (env x ty)
  (map (fn (b) (if (and (pe-dynamic? (item b 1)) (eq (item (item b 1) 1) x)) (list (item b 0) (pe-d x ty)) b)) env)))

; An arm runs after the code before it, so it sees the tag tests that code emitted.
(define pe-arm (fn (e env outer)
  (let ((blk (pe-block-from outer)) (pv (pe e env blk)))
    (list (pe-close blk (pe-residual pv blk)) (pe-type pv)))))
(define pe-block-from (fn (outer)
  (let ((b (pe-block))) (do (store! b 3 (load outer 3)) b))))

(define pe-if (fn (e env blk)
  (let ((c (item e 1)) (then (item e 2)) (els (if (eq (len e) 4) (item e 3) ()))
        (pc (pe c env blk)))
    (if (pe-static? pc)
      (pe (if (eq (pe-value pc) false) els (if (nil? (pe-value pc)) els then)) env blk)
      (let ((a (pe-arm then (pe-refine-tag blk pc (pe-refine c env)) blk)) (b (pe-arm els env blk)))
        (pe-emit blk (list 'if (pe-residual pc blk) (item a 0) (item b 0))
                 (pe-join (item a 1) (item b 1))))))))

; ---- control stays residual; the body is specialized inside it --------------------------
(define pe-reset (fn (body env blk)
  (let ((arm (pe-arm body env blk))) (pe-emit blk (list 'reset (item arm 0)) 'any))))
; The continuation is bound only when the body names it: otherwise every closure and residual
; call made in the body would carry it as a dynamic argument, and the printer would see a
; resumed continuation where the program never uses one.
(define pe-resumes? (fn (k t)
  (if (eq t k) true
  (if (and (list? t) (not (nil? t)))
    (if (or (eq (first t) 'quote) (and (eq (first t) 'shift) (eq (item t 1) k))) false
      (any? (fn (s) (pe-resumes? k s)) t))
    false))))
(define pe-shift (fn (k body env blk)
  (let ((kx (pe-gensym "k"))
        (arm (pe-arm body (if (pe-resumes? k body) (cons (list k (pe-d kx 'any)) env) env) blk)))
    (pe-emit blk (list 'shift kx (item arm 0)) 'any))))

; ---- applications -----------------------------------------------------------------------
(define pe-app (fn (e env blk)
  (let ((pf (pe (first e) env blk))
        (args (map (fn (a) (pe a env blk)) (rest e))))
    (pe-apply pf args blk))))

(define pe-apply (fn (pf args blk)
  (if (pe-closure? pf) (pe-call-closure pf (item pf 1) (item pf 2) (item pf 3) args blk)
  (if (pe-dynamic? pf) (pe-emit-call (item pf 1) args blk 'any)
  (let ((f (pe-value pf)))
    (if (eq (first f) 'prim) (pe-prim (item f 1) args blk)
    (if (eq (first f) 'closure) (pe-call-closure pf (item f 1) (item f 2) (pe-env-of (item f 3)) args blk)
    (pe-emit-call (pe-quote f) args blk 'any))))))))

(define pe-emit-call (fn (fx args blk ty)
  (pe-emit blk (cons fx (map (fn (a) (pe-residual a blk)) args)) ty)))

; A kernel closure's environment holds values: all static.
(define pe-env-of (fn (env) (map (fn (pair) (list (item pair 0) (pe-s (item pair 1)))) env)))

; ---- primitives: pure with static arguments fold; type tests fold on known types --------
; fn-arity of a closure made during specialization is known: its parameter count.
(define pe-arity-op (fn (name args)
  (if (and (eq name 'fn-arity) (and (eq (len args) 1) (pe-closure? (first args))))
    (list (pe-s (pe-arity-of (item (first args) 1))))
    ())))
(define pe-arity-of (fn (params) (if (sym? params) -1 (len params))))
(define pe-prim (fn (name args blk)
  (let ((arity (pe-arity-op name args)))
  (if (not (nil? arity)) (first arity)
  (let ((shaped (pe-list-op name args)))
    (if (not (nil? shaped)) (first shaped)
      (let ((mem (pe-memory name args blk)))
        (if (not (nil? mem)) (first mem)
          (let ((tag (pe-tag-test name args blk)))
            (if (not (nil? tag)) (first tag) (pe-prim-row name args blk)))))))))))

; A tag test on a dynamic variable: folded when the variable's type is known, else emitted once
; per block and reused by every later test of the same variable.
(define pe-tag-test (fn (name args blk)
  (let ((test (assoc name pe-type-tests)))
    (if (or (nil? test) (not (eq (len args) 1))) ()
    (if (not (pe-dynamic? (first args))) ()
      (let ((known (pe-type-test name args)))
        (if (not (nil? known)) (list (pe-s known))
          (let ((key (list name (item (first args) 1))) (hit (assoc key (load blk 3))))
            (if (nil? hit)
              (let ((pv (pe-emit-call name args blk 'bool)))
                (do (store! blk 3 (cons (list key (item pv 1)) (load blk 3))) (list pv)))
              (list (pe-d (item hit 1) 'bool)))))))))))

; List rows on partially static lists: building one keeps its items; reading a static
; position, the length, a static slice or a concatenation of known lists folds.
(define pe-static-int? (fn (pv) (and (pe-static? pv) (int? (pe-value pv)))))
(define pe-list-op (fn (name args)
  (if (and (eq name 'list) (not (all? pe-static? args))) (list (list 'l args))
  (if (not (any? pe-plist? args)) ()
  (pe-list-read name args)))))
(define pe-list-read (fn (name args)
  (let ((xs (pe-as-items (first args))))
    (if (and (eq name 'item) (pe-static-int? (item args 1))) (pe-item xs (pe-value (item args 1)))
    (if (eq name 'len) (list (pe-s (len xs)))
    (if (and (eq name 'slice) (and (pe-static-int? (item args 1)) (pe-static-int? (item args 2))))
      (list (pe-make-list (slice xs (pe-value (item args 1)) (pe-value (item args 2)))))
    (if (and (eq name 'concat) (all? pe-known-list? args))
      (list (pe-make-list (concat xs (pe-as-items (item args 1)))))
    (if (eq name 'eq) (pe-list-eq args)
    (if (eq name 'list?) (list (pe-s true))
    (if (any? (fn (n) (eq n name)) '(int? f64? bytes? sym?)) (list (pe-s false))
    ()))))))))))
(define pe-item (fn (xs i) (if (and (<= 0 i) (< i (len xs))) (list (item xs i)) ())))
(define pe-make-list (fn (pvs) (if (all? pe-static? pvs) (pe-s (map pe-value pvs)) (list 'l pvs))))
; A known list equals () exactly when it is empty; two lists of different lengths differ.
(define pe-list-eq (fn (args)
  (let ((a (item args 0)) (b (item args 1)))
    (if (and (pe-known-list? a) (pe-known-list? b))
      (if (eq (len (pe-as-items a)) (len (pe-as-items b)))
        (if (eq (len (pe-as-items a)) 0) (list (pe-s true)) ())
        (list (pe-s false)))
      ()))))

(define pe-prim-row (fn (name args blk)
  (let ((info (prim-info name)))
    (let ((folded (if (and (not (nil? info)) (and (eq (item info 2) 'pure) (all? pe-static? args)))
                      (try-prim name (map pe-value args)) ())))
      (if (not (nil? folded)) (pe-s (first folded))
        (let ((known (pe-type-test name args)))
          (if (not (nil? known)) (pe-s known)
            (pe-emit-call name args blk (pe-result-type name info args)))))))))

(define pe-type-test (fn (name args)
  (let ((test (assoc name pe-type-tests)))
    (if (or (nil? test) (not (eq (len args) 1))) ()
      (let ((ty (pe-type (first args))))
        (if (eq ty (item test 1)) true
        (if (or (eq ty 'any) (eq ty 'num)) () false)))))))

(define pe-arith '(+ - * /))
(define pe-result-type (fn (name info args)
  (if (nil? info) 'any
    (let ((declared (item info 3)))
      (if (and (any? (fn (n) (eq n name)) pe-arith) (all? (fn (a) (eq (pe-type a) 'int)) args)) 'int
      (if (and (any? (fn (n) (eq n name)) pe-arith) (all? (fn (a) (eq (pe-type a) 'f64)) args)) 'f64
      (if (or (eq declared 'num) (eq declared 'int) (eq declared 'f64) (eq declared 'bytes)
              (eq declared 'bool) (eq declared 'list) (eq declared 'sym)) declared 'any)))))))

;; ---- closure calls: unfold, or call a memoized residual function ------------------------
; A call's skeleton is its PE values with every dynamic variable blanked: two calls with
; equal skeletons share one residual function. The dynamic variables (of the arguments and of
; the closures' environments, in traversal order) become that function's parameters, so a
; residual function is closed and can live at top level.
(define pe-skel (fn (pv)
  (if (pe-dynamic? pv) (list 'd () (item pv 2))
  (if (pe-plist? pv) (list 'l (map pe-skel (pe-items pv)))
  (if (pe-closure? pv) (list 'c (item pv 1) (item pv 2) (pe-env-skel (item pv 3)))
  pv)))))
(define pe-env-skel (fn (env) (map (fn (b) (list (item b 0) (pe-skel (item b 1)))) env)))

(define pe-dyns (fn (pv)
  (if (pe-dynamic? pv) (list (item pv 1))
  (if (pe-plist? pv) (fold (fn (acc x) (concat acc (pe-dyns x))) () (pe-items pv))
  (if (pe-closure? pv) (fold (fn (acc b) (concat acc (pe-dyns (item b 1)))) () (item pv 3))
  ())))))

; Rebuilds pv with its dynamic variables replaced, in traversal order, by the names left in
; the cell `names`.
(define pe-rebuild (fn (pv names)
  (if (pe-dynamic? pv)
    (let ((left (load names 0))) (do (store! names 0 (rest left)) (pe-d (first left) (item pv 2))))
  (if (pe-plist? pv) (list 'l (map (fn (x) (pe-rebuild x names)) (pe-items pv)))
  (if (pe-closure? pv)
    (list 'c (item pv 1) (item pv 2) (map (fn (b) (list (item b 0) (pe-rebuild (item b 1) names))) (item pv 3)))
  pv)))))

(define pe-active (alloc 1))
(store! pe-active 0 ())
(define pe-fn-key (fn (pf) (term-id (pe-skel pf))))

(define pe-call-closure (fn (pf params body env args blk)
  (pe-call pf (pe-formals params) body env (pe-pack params args) blk)))
(define pe-call (fn (pf params body env args blk)
  (let ((active (assoc (pe-fn-key pf) (load pe-active 0))) (budget (load pe-state 3)))
    (if (and (nil? active) (or (< 0 budget) (and (pe-small? body) (pe-foldable? args))))
      (pe-unfold pf params body env args blk)
      (pe-residual-call (if (nil? active) 0 pe-loop-budget) pf (pe-generalize (pe-pad args params) active pf blk) blk)))))

(define pe-with-active (fn (pf args thunk)
  (let ((saved (load pe-active 0)))
    (do (store! pe-active 0 (cons (list (pe-fn-key pf) args) saved))
        (let ((result (thunk))) (do (store! pe-active 0 saved) result))))))

(define pe-unfold (fn (pf params body env args blk)
  (do (store! pe-state 3 (- (load pe-state 3) (pe-size body)))
      (let ((padded (pe-pad args params)))
        (pe-with-active pf padded (fn () (pe body (pe-bind-all params padded env) blk)))))))

; A small body is unfolded when an argument has something to fold: a static value, a known type,
; or a closure (a loop step handed to its driver, which calls it). Unfolding it otherwise costs
; specialization time without any fold to show for it.
(define pe-small-size 24)
(define pe-small? (fn (body) (< (pe-size body) pe-small-size)))
(define pe-foldable? (fn (args)
  (any? (fn (a) (or (pe-static? a) (or (pe-closure? a) (and (pe-dynamic? a) (not (eq (item a 2) 'any)))))) args)))

; The unfold budget is charged by the size of the body inlined, which bounds code growth.
(define pe-size (fn (t) (if (list? t) (fold (fn (acc x) (+ acc (pe-size x))) 1 t) 1)))

(define pe-pad (fn (args params)
  (if (< (len args) (len params)) (pe-pad (append1 args (pe-s ())) params) args)))

; An argument stays as it is only if the active unfolding had the same skeleton there and it
; is not a static list; otherwise it becomes dynamic (a static value is quoted into the call,
; a closure is lifted).
(define pe-generalize (fn (args active pf blk)
  (pe-generalize-each args (if (nil? active) () (item active 1)) pf blk)))
; A loop step passes itself on: a closure equal to the callee stays static, so the residual
; function is specialized to it and its recursive call sees the parameters' types.
(define pe-self? (fn (pf a) (and (pe-closure? a) (eq (pe-skel a) (pe-skel pf)))))
(define pe-keep? (fn (a b)
  (and (not (nil? b))
       (and (eq (pe-skel a) (pe-skel b))
            (not (and (pe-static? a) (list? (pe-value a))))))))
(define pe-generalize-each (fn (args before pf blk)
  (if (nil? args) ()
    (let ((a (first args)) (b (if (nil? before) () (first before))))
      (cons (if (or (pe-dynamic? a) (or (pe-self? pf a) (pe-keep? a b))) a (pe-d (pe-residual a blk) (pe-type a)))
            (pe-generalize-each (rest args) (if (nil? before) () (rest before)) pf blk))))))

(define pe-residual-call (fn (budget pf args blk)
  (let ((whole (cons pf args))
        (key (term-id (map pe-skel whole)))
        (memo (assoc key (load pe-state 2)))
        (name (if (nil? memo) (pe-specialize budget key whole) (item memo 1)))
        (vars (fold (fn (acc pv) (concat acc (pe-dyns pv))) () whole)))
    (do (map (fn (v) (pe-escape-var! blk v)) vars) (pe-emit blk (cons name vars) 'any)))))

; A residual function's body spends its own unfold budget, and the caller's is restored after it.
; A body is given budget only when recursion enters it (a loop step): the others are called.
(define pe-loop-budget 300)
(define pe-with-budget (fn (budget thunk)
  (let ((saved (load pe-state 3)))
    (do (store! pe-state 3 budget)
        (let ((result (thunk))) (do (store! pe-state 3 saved) result))))))
(define pe-specialize (fn (budget key whole)
  (let ((name (pe-gensym "f")) (inner (pe-block))
        (formals (map (fn (x) (pe-gensym "a")) (fold (fn (acc pv) (concat acc (pe-dyns pv))) () whole)))
        (names (let ((cell (alloc 1))) (do (store! cell 0 formals) cell)))
        (rebuilt (map (fn (pv) (pe-rebuild pv names)) whole))
        (pf (first rebuilt)) (args (rest rebuilt)))
    (do (store! pe-state 2 (cons (list key name) (load pe-state 2)))
        (store! pe-state 4 (cons (list name (first whole)) (load pe-state 4)))
        (let ((result (pe-with-budget budget (fn () (pe-with-active pf args (fn () (pe-enter pf args inner)))))))
          (do (store! pe-state 1 (cons (list 'define name (list 'fn formals (pe-close inner (pe-residual result inner))))
                                       (load pe-state 1)))
              name))))))

; Enters a closure's body with its parameters bound (no unfold budget spent).
(define pe-enter (fn (pf args blk)
  (if (pe-closure? pf)
    (pe (item pf 2) (pe-bind-all (pe-formals (item pf 1)) args (item pf 3)) blk)
    (let ((f (pe-value pf)))
      (pe (item f 2) (pe-bind-all (pe-formals (item f 1)) args (pe-env-of (item f 3))) blk)))))

(define pe-program (fn (e) (pe-program-with e () ())))
