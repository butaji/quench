; mix-bta.qc: the binding-time analysis (JGS 1993, chapter 5) and the annotation of core terms
; (mix-resolve.qc) as the two-level program mix-spec.qc specializes. Polyvariant: one division
; per function and argument binding times (`variant`), the least fixpoint of the program's
; binding-time constraints.
;
; A binding time is a boolean: #t dynamic. A term is static when its value and every effect it
; has are computable at specialization time. A set! makes its variable dynamic when a dynamic
; conditional, loop or fn lies between the variable's binding and the set! (the variable's
; dynamic level is lower than the set!'s).
;
; A call is memoized (residual, specialized per static arguments) when it is recursive (callee
; and caller in one strongly connected component of the call graph), lies under dynamic control
; in its caller and does not descend known structure. A fully dynamic loop can also be
; shared at entry, as can a residual helper. A memoized call's static argument that is neither
; a constant, a part of a static value (get) nor the callee's
; own parameter passed on is generalized: its parameter becomes dynamic, so a program point has
; finitely many static variants.

(define CHANGED #f)
; Per core term: its binding time, and whether a call term is memoized.
(define NBT nil)
(define MEMO nil)
; Function name -> representative of its strongly connected component.
(define COMPONENTS nil)

(define (set-dlv! fi slot dl) (put! (get fi "dlv") slot dl))

(define (dyn? fi slot) (if (get (get fi "bt") slot) #t #f))

; The cause graph: REASON["variant/slot"] = (kind, the key of the slot it comes from or nil, the root
; term's text, the function the root is in). Recorded at the transition only (first reason).
(define REASON nil)
(define BT-ROOTS "")

; A raise makes slot dynamic for reason `kind` at term t, which lives in src (fi, or the caller for
; a generalization).
(define (raise fi slot d kind t src)
  (if (and d (not (dyn? fi slot)))
      (do (put! (get fi "bt") slot #t)
          (put! REASON (.. (get fi "name") "/" slot) (cause kind t src))
          (touch-rec fi))))

; A reason: a dynamic variable or call argument is an edge to its slot; any other dynamic term is
; followed to its dynamic child, and a term with none (an intrinsic one, a static generalized arg)
; is a root.
(define (cause kind t src)
  (if (or (= kind "bound") (= kind "gen"))
      (let ((leaf (leaf-of t src)))
        (if (get leaf 1)
            (list kind (get leaf 1) (bt-show (get leaf 2) 2) (get src "base"))
            (list (if (= kind "bound") "intrinsic" kind) nil (bt-show (get leaf 2) 2) (get src "base"))))
      (let ((description (if (= kind "boxed")
                             (.. (bt-show (get t 1) 1) " in " (bt-consumer (get t 2)))
                             (bt-show t 2))))
        (list kind nil description (get src "base")))))

; (pred, term): pred is the slot key of a dynamic variable leaf of t in src, nil at a root.
(define (leaf-of t src)
  (cond ((= (get t 1) "var")
         (if (dyn? src (get t 2)) (list (.. (get src "name") "/" (get t 2)) t) (list nil t)))
        ((and (= (get t 1) "prim") (get ALWAYS-DYNAMIC (get t 2))) (list nil t))
        (else (leaf-child t src 2))))

(define (leaf-child t src i)
  (cond ((> i (len t)) (list nil t))
        ((and (pair? (get t i)) (get NBT (get t i))) (leaf-of (get t i) src))
        (else (leaf-child t src (+ i 1)))))

(define (level dl d) (if d (+ dl 1) dl))

; The children of e from position i on: fold-from threads f's result through them in order, each-from
; calls f on each.
(define (fold-from e i f acc)
  (if (> i (len e)) acc (fold-from e (+ i 1) f (f (get e i) acc))))
(define (each-from e i f)
  (if (<= i (len e)) (do (f (get e i)) (each-from e (+ i 1) f))))

(define (an e fi dl)
  (let ((d ((get AN (get e 1)) e fi dl)))
    (put! NBT e d)
    d))

; Every child must be annotated even after the first dynamic operand.
(define (an-from e i fi dl)
  (fold-from e i (fn (c d) (if (an c fi dl) #t d)) #f))

(define (an-if e fi dl)
  (let ((c (an (get e 2) fi dl)))
    (let ((t (an (get e 3) fi (level dl c))) (f (an (get e 4) fi (level dl c))))
      (or c t f))))

(define (an-let e fi dl)
  (let ((slot (get e 2)))
    (if (written? fi slot) (force (get e 3) fi))
    (let ((i (an (get e 3) fi dl)))
      (put! (get fi "initializers") slot (get e 3))
      (if (bounded-arg? (get e 3) fi) (mark (get fi "bounded") slot))
      (raise fi slot i "bound" (get e 3) fi)
      (set-dlv! fi slot dl)
      (let ((b (an (get e 4) fi dl)))
        (or i b (dyn? fi slot))))))

(define (an-set e fi dl)
  (if (written? fi (get e 2)) (force (get e 3) fi))
  (let ((x (an (get e 3) fi dl)) (slot (get e 2)))
    (raise fi slot (or x (> dl (or (get (get fi "dlv") slot) 0))) (if x "bound" "control") (if x (get e 3) (list "var" slot)) fi)
    (dyn? fi slot)))

; A constant test is a loop only an escape ends: dynamic, never unrolled.
(define (an-while e fi dl)
  (let ((c (or (an (get e 2) fi dl) (= (get (get e 2) 1) "const"))))
    (or (an (get e 3) fi (level dl c)) c)))

(define (an-logic e fi dl)
  (let ((a (an (get e 2) fi dl)))
    (or (an (get e 3) fi (level dl a)) a)))

; A table something writes (put!) is dynamic: (table) always, a constructed or copied table that is written, the
; variable holding one (and so what it is bound or set to, or passed as) and the value it was
; read from. (A static table a function returns and its caller writes fails as residual.)
(define NFORCED nil)

(define (mark t k)
  (if (not (get t k))
      (do (put! t k #t)
          (set! CHANGED #t))))

(define (force e fi)
  (let ((t (get e 1)))
    (cond ((= t "var") (raise fi (get e 2) #t "forced" e fi) (mark (get fi "written") (get e 2)))
          ((and (= t "prim") (= (get e 2) "get")) (force (get e 3) fi))
          ((and (= t "prim") (get CARRIERS (get e 2))) (mark NFORCED e))
          ((= t "if") (force (get e 3) fi) (force (get e 4) fi))
          ((or (= t "let") (= t "cell") (= t "steal")) (force (get e 4) fi))
          ((= t "do") (force (get e (len e)) fi)))))

(define (written? fi slot) (get (get fi "written") slot))

; A new table is residual; a stable fact folds when residual, under its dependency.
(define ALWAYS-DYNAMIC (tag-set '("break" "table" "stable" "stable-field" "method" "call*" "list*")))

(define (an-prim e fi dl)
  (let ((op (get e 2)) (d (an-from e 3 fi dl)))
    (cond ((= op "put!") (force (get e 3) fi) #t)
          ((get ALWAYS-DYNAMIC op) #t)
          (else (or d (get NFORCED e) #f)))))

(define (an-fn e fi dl)
  (bind-dynamic-slots e fi (+ dl 1) "fnparam" e)
  (an (get e 3) fi (+ dl 1))
  #t)

; The parameter list is static; the slot of the cells static, set at the body's level.
(define (an-fnc e fi dl)
  (an-params e fi dl)
  (set-dlv! fi (get e 2) (+ dl 1))
  (an (get e 5) fi (+ dl 1))
  #t)

(define (an-params e fi dl) (if (an (get e 3) fi dl) (bta-error "a parameter list is dynamic")))

; A multiple-value binding has one producer or an iterator triple,
; followed by its body. Cell variants also carry a static parameter list.
; Analysis and lifting must visit exactly the same runtime inputs.
(define (binding-inputs e i visit)
  (if (< i (len e))
      (do (visit (get e i)) (binding-inputs e (+ i 1) visit))))

(define (each-binding-input e visit)
  (binding-inputs e (if (cell-binding? (get e 1)) 4 3) visit))

(define (cell-binding? t) (or (= t "letvc") (= t "forinc")))
(define (iterator-binding? t) (or (= t "forin") (= t "forinc")))

(define (an-binding e fi dl)
  (let ((cells (cell-binding? (get e 1))) (inner (level dl (iterator-binding? (get e 1)))))
    (if cells (an-params e fi dl))
    (each-binding-input e (fn (input) (an input fi dl)))
    (if cells (set-dlv! fi (get e 2) inner)
        (if (= (get e 1) "letv")
            (bind-dynamic-slots e fi inner "bound" (get e 3))
            (bind-dynamic-slots e fi inner "slots" e)))
    (an (get e (len e)) fi inner)
    #t))

(define (an-cell e fi dl)
  (an (get e 5) fi dl)
  (an (get e 6) fi dl)
  (an (get e 3) fi dl)
  (set-dlv! fi (get e 2) dl)
  (an (get e 4) fi dl))

; Unfolding a dynamic argument still emits a residual binding, even when
; the body itself is static. Annotation and cell transfer must agree about
; that boundary or a static cell descriptor can leak into runtime values.
(define (residual-result? g)
  (or (get g "res") (dyn-param-from? g 1)))

(define (dyn-param-from? g i)
  (and (<= i (get g "nparams"))
       (or (dyn? g i) (dyn-param-from? g (+ i 1)))))

; Called only on a call edge. A singleton is recursive on its self-edge.
(define (same-scc? f g)
  (= (get COMPONENTS (get f "base")) (get COMPONENTS (get g "base"))))

; A division records the binding time of each argument in source order.
; Analyze every argument before deciding whether recursion generalizes it.
(define (argument-times e fi dl)
  (fold-from e 3 (fn (c times) (conj times (an c fi dl))) (list)))

; Generalization is an edge between divisions of the same function.
; An argument that is already dynamic cannot grow at specialization
; time. It must not raise the corresponding slot of a different division.
(define (raised-times e fi times i out)
  (if (> i (len times)) out
      (raised-times e fi times (+ i 1)
        (conj out (or (get times i) (not (bounded-arg? (get e (+ i 2)) fi)))))))

; Join growing positions from recursive calls with the same input
; division. A matching entry call must use the same loop as its back edge.
(define (record-generalization base times e fi)
  (let ((key (.. base "@" (pattern times)))
        (old (or (get GEN key) times))
        (raised (raised-times e fi old 1 (list))))
    (if (not (= (pattern old) (pattern raised)))
        (do (put! GEN key raised) (touch-name base)))))

; Each edge raises at least one static slot. Follow the chain to its
; fixed point regardless of the order in which the rules were discovered.
(define (generalized-times base times)
  (let ((next (get GEN (.. base "@" (pattern times)))))
    (if next (generalized-times base next) times)))

(define (note-dynamic-args base times some i)
  (if (<= i (len times))
      (do (if (and (get times i) (not (get some i))) (do (mark some i) (touch-name base)))
          (note-dynamic-args base times some (+ i 1)))))

(define (force-written-args e fi g)
  (fold-from e 3 (fn (c k) (do (if (written? g k) (force c fi)) (+ k 1))) 1))

; A declared descent on a known input can unfold even when another
; variant generalized that input while walking dynamic program text.
(define (an-call e fi dl)
  (let ((target (get e 2)) (g0 (get FNS target)) (base (get g0 "base")))
    (if (not (= (- (len e) 2) (get g0 "nparams"))) (bta-error (.. "wrong argument count to " target)))
    (let ((times (argument-times e fi dl))
          (slot (declared "STRUCTURAL" base))
          (descends (if (= (kind slot) "int") (not (get times slot)) (and slot (static-structure? g0 times))))
          (recur (and (not descends) (or (and (> dl 0) (same-scc? fi g0)) (declared "MEMOIZED" base))))
          (bts (if descends times
                   (do (if recur (record-generalization base times e fi))
                       (generalized-times base times)))))
      (note-dynamic-args base bts (get g0 "some-dyn") 1)
      (let ((g (variant g0 (.. target "@" (pattern bts)) bts e fi)))
        (register-call e fi g)
        (force-written-args e fi g)
        ; generalized-times returns its input unchanged if no rule fired.
        ; Share a fully dynamic loop at entry. With static slots remaining,
        ; unfolding preserves their values and captured cells at this site.
        (let ((memo (and (not descends)
                         (or recur (shared-helper? g)
                             (and (not (= times bts)) (all-dynamic? g 1 (get g "nparams") nil))))))
          (put! MEMO e memo)
          (if memo (do (mark-callee g "memoized") (generalize e fi g)))
          (or memo (residual-result? g)))))))

; Whether a call to STRUCTURAL g0 walks static structure: every parameter it descends (passes parts
; of on, itself or through its callees) is static, and one is. Only such a call unfolds whatever the
; control; one whose descended structure is partly dynamic (a program text known only at run time,
; or a list whose bound is dynamic) is memoized like any other recursion. (A call with only some of
; its walked structure static unfolds a loop whose bound is dynamic forever.)
(define (static-structure? g0 bts)
  (static-walk? (get g0 "walked") bts 1 #f))

(define (static-walk? walked bts i found)
  (cond ((> i (len bts)) found)
        ((not (get walked i)) (static-walk? walked bts (+ i 1) found))
        ((get bts i) #f)
        (else (static-walk? walked bts (+ i 1) #t))))

; A walk is a projection from a parameter passed to a call, or an
; unchanged argument forwarded to a position the callee walks. An alias
; remembers both the original parameter and whether a projection occurred.
(define (scan-walked e out g aliases)
  (cond ((or (not (pair? e)) (= (get e 1) "const")) out)
        ((= (get e 1) "let")
         (let ((init (get e 3)) (root (walk-root init aliases g))
               (next (scan-walked init out g aliases)))
           (scan-walked (get e 4) next g (if root (assoc aliases (get e 2) root) aliases))))
        ((= (get e 1) "call")
         (let ((walked (get (get FNS (get e 2)) "walked")))
           (fold-from e 3 (fn (c o) (scan-walked c o g aliases)) (walk-arguments e 3 out g aliases walked))))
        (else (fold-from e 2 (fn (c o) (scan-walked c o g aliases)) out))))

(define (walk-arguments e i out g aliases walked)
  (if (> i (len e)) out
      (let ((root (walk-root (get e i) aliases g)))
        (walk-arguments e (+ i 1)
          (if (and root (or (get root 2) (and walked (get walked (- i 2)))) (not (get out (get root 1))))
              (assoc out (get root 1) #t) out)
          g aliases walked))))

(define (get-chain? a) (and (pair? a) (= (get a 1) "prim") (= (get a 2) "get")))

(define (walk-root a aliases g)
  (cond ((not (pair? a)) nil)
        ((= (get a 1) "var")
         (let ((slot (get a 2)))
           (cond ((get (get g "assigned") slot) nil)
                 ((<= slot (get g "nparams")) (list slot #f))
                 (else (get aliases slot)))))
        ((get-chain? a)
         (let ((base (walk-root (get a 3) aliases g)))
           (if base (list (get base 1) #t) nil)))
        (else nil)))

; The position sets only grow. Compare membership rather than table
; identity, since persistent updates can copy an unchanged accumulator.
(define (walk-grew? old next n)
  (and (> n 0)
       (or (and (get next n) (not (get old n)))
           (walk-grew? old next (- n 1)))))

(define (walked-params names)
  (if (walk-round names 1 #f) (walked-params names)))

(define (walk-round names i changed)
  (if (> i (len names)) changed
      (let ((g (get FNS (get names i))) (old (get g "walked"))
            (next (scan-walked (get g "core") (or old (list)) g (list)))
            (grew (or (not old) (walk-grew? old next (get g "nparams")))))
        (if grew (put! g "walked" next))
        (walk-round names (+ i 1) (or changed grew)))))

; Binding times (or a set of positions) as a pattern "SD..".
(define (pattern bts)
  (pattern-from bts 1 (len bts) ""))

(define (pattern-from bts i n key)
  (if (> i n) key
      (pattern-from bts (+ i 1) n (.. key (if (get bts i) "D" "S")))))

; Final divisions use a sparse slot table. Only parameter slots belong to
; the key, even when a later local has been made dynamic.
(define (division-key g)
  (pattern-from (get g "bt") 1 (get g "nparams") (.. (get g "base") "@")))

; The variants annotated: the entry, then each as an annotated call first reaches it.
(define ANNOTATED nil)
; Function and input division -> the next, more dynamic division.
(define GEN nil)

; Function records by variant key, and the call each call term goes to.
(define VARIANTS nil)
(define SITE nil)
; The functions analyzed: the entry, then each variant as a call first reaches it.
(define LIVE nil)

; The variant of g0 for argument binding times bts: its own resolved body, so every term of it
; carries its own binding time.
(define (variant g0 key bts e fi)
  (or (get VARIANTS key)
      (let ((info (fn-info key (get g0 "params") (get g0 "form") (get g0 "bi")))
            (base (assoc info "base" (get g0 "base")))
            (facts (assoc base "helper" (get g0 "helper")))
            (division (assoc (assoc facts "assigned" (get g0 "assigned")) "bt" (copy bts)))
            (g (resolve-fn division)))
        (record-arguments key bts e fi 1)
        (put! VARIANTS key g)
        (put! FNS key g)
        (go-live! g key)
        g)))

(define (record-arguments key bts e fi i)
  (if (<= i (len bts))
      (do (if (get bts i) (put! REASON (.. key "/" i) (arg-cause e i fi)))
          (record-arguments key bts e fi (+ i 1)))))

; The reason call e makes its callee's parameter i dynamic: its argument (dynamic, or generalized
; when unbounded), or else the generalized pattern the call adopted.
(define (arg-cause e i fi)
  (let ((a (get e (+ i 2))))
    (cond ((get NBT a) (cause "bound" a fi))
          ((bounded-arg? a fi) (list "adopt" nil (.. "pattern of " (get e 2)) (get fi "base")))
          (else (cause "gen" a fi)))))

; A loop or a decision tree with no static arguments can be shared across
; call sites. Only loops use the union of divisions for termination. For a
; decision tree require this particular variant to be fully dynamic, so a
; static discriminant still selects its branch during specialization.
(define (shared-helper? g)
  (let ((helper (get g "helper")) (n (get g "nparams")))
    (and helper (> n 0)
         (all-dynamic? g 1 n (and (= helper "loop") (get (get FNS (get g "base")) "some-dyn"))))))

(define (all-dynamic? g i n some)
  (or (> i n)
      (and (or (dyn? g i) (and some (get some i))) (all-dynamic? g (+ i 1) n some))))

(define LOOPS (tag-set '("while" "for" "loop" "forin" "forinc")))
(define NONLOCAL (tag-set '("gget" "gset" "throw" "throw*" "esc" "fn" "fnc")))

; Variant resolution numbers the same bindings in the same order. Compute
; the assigned slots and helper classification once on the source function.
; Even a write after a recursive call invalidates a proposed alias.
; Collect outgoing edges here too. Only the source function needs them,
; and only calls left after resolution belong to its graph.
(define (source-facts e facts)
  (cond ((or (not (pair? e)) (= (get e 1) "const")) facts)
        (else
         (let ((t (get e 1)))
           (fold-from e 2 source-facts
             (cond ((= t "set") (assoc facts "assigned" (assoc (get facts "assigned") (get e 2) #t)))
                   ((= t "call")
                    (let ((name (get e 2)) (seen (get facts "seen")))
                      (if (get seen name) facts
                          (assoc (assoc facts "seen" (assoc seen name #t))
                                 "calls" (conj (get facts "calls") name)))))
                   ((get NONLOCAL t) (assoc facts "nonlocal" #t))
                   ((get LOOPS t) (assoc facts "loop" #t))
                   ((= t "if") (assoc facts "branches" (+ 1 (get facts "branches"))))
                   (else facts)))))))


(define (prepare-function name)
  (let ((g (resolve-fn (get FNS name)))
        (facts (source-facts (get g "core")
                 (record-of (list "assigned" (list) "branches" 0 "seen" (list) "calls" (list)))))
        (helper (and (not (get facts "nonlocal"))
                     (if (get facts "loop") "loop" (>= (get facts "branches") 4)))))
    (put! FNS name (record-from g (list "base" name "assigned" (get facts "assigned")
                                        "some-dyn" (table) "helper" helper) 1))
    (get facts "calls")))

; Whether argument a never grows a static value along a recursion: a constant, a part of a value,
; or a parameter of the caller passed on unchanged (Glenstrup and Jones: in-situ non-increasing).
(define (bounded-arg? a fi)
  (let ((t (get a 1)))
    (or (= t "const")
        (and (= t "prim") (= (get a 2) "get"))
        (and (= t "var")
             (not (get (get fi "assigned") (get a 2)))
             (or (<= (get a 2) (get fi "nparams"))
                 (get (get fi "bounded") (get a 2)))))))

(define (generalize e fi g)
  (generalize-from e fi g 1))

(define (generalize-from e fi g i)
  (if (<= i (get g "nparams"))
      (let ((a (get e (+ i 2))))
        (if (not (bounded-arg? a fi)) (raise g i #t "gen" a fi))
        (generalize-from e fi g (+ i 1)))))

; The loop variable is dynamic, set at the body's level.
(define (an-for e fi dl)
  (an (get e 3) fi dl)
  (an (get e 4) fi dl)
  (an (get e 5) fi dl)
  (raise fi (get e 2) #t "loop" e fi)
  (set-dlv! fi (get e 2) (+ dl 1))
  (an (get e 6) fi (+ dl 1))
  #t)

; The variables a binder makes (function parameters, let-values, forin): dynamic, set at level `dl`.
; Their cause is `t`: a let-values slot takes its producer, as a let does, so a value parsed from
; dynamic text keeps the text's root.
(define (bind-dynamic-slots e fi dl reason t)
  (each-from (get e 2) 1 (fn (slot) (raise fi slot #t reason t fi) (set-dlv! fi slot dl))))

(define AN
  (record-of (list
    "const" (fn (e fi dl) #f)
    "var" (fn (e fi dl) (dyn? fi (get e 2)))
    "glob" (fn (e fi dl) #f)
    "ext" (fn (e fi dl) #t)
    "if" an-if
    "do" (fn (e fi dl) (an-from e 2 fi dl))
    "let" an-let
    "set" an-set
    "while" an-while
    "for" an-for
    "at" (fn (e fi dl) (an (get e 2) fi dl) (an (get e 3) fi dl))
    "loop" (fn (e fi dl) (an (get e 2) fi dl) (an (get e 3) fi (+ dl 1)) #t)
    "forin" an-binding
    "letv" an-binding
    "va" (fn (e fi dl) (an (get e 3) fi dl) #t)
    "vaview" (fn (e fi dl) (an-from e 4 fi dl) #t)
    "throw*" (fn (e fi dl) (an-from e 3 fi dl) #t)
    "call" an-call
    "prim" an-prim
    "fn" an-fn
    "fnc" an-fnc
    "letvc" an-binding
    "forinc" an-binding
    "dcall" (fn (e fi dl) (an-from e 2 fi dl) #t)
    "and" an-logic
    "or" an-logic
    "cell" an-cell
    ; A stolen parameter's variable is the cell: the parameter is dynamic.
    "steal" (fn (e fi dl) (raise fi (get e 3) #t "cell" e fi) (an (get e 5) fi dl) (an (get e 6) fi dl) (an (get e 4) fi dl) #t)
    "cget" (fn (e fi dl) #t)
    "cset" (fn (e fi dl) (an (get e 3) fi dl) #t)
    "esc" (fn (e fi dl) (an (get e 4) fi dl) #t)
    "throw" (fn (e fi dl) (an (get e 3) fi dl) #t)
    "gget" (fn (e fi dl) (an (get e 2) fi dl) #t)
    "gset" (fn (e fi dl) (an-from e 2 fi dl) #t))))

;; ---- cells and escapes as values ----
; A cell is a residual variable and an escape a residual return, break or goto while they stay
; static. A static value holding one that a residual context needs (it would be lifted, or passed
; into another residual function) cannot be: the cell is made a run-time box and the escape a
; run-time one (mixrt.rs) from the start (the slot dynamic), and so is every static structure
; that carries it there. A residual function (a closure, or the body of a run-time escape) that
; throws to an escape made outside it makes that escape a run-time one too.

; The flow is tracked for each kind: "cell" slots and "esc" slots, and what holds them.
(define (holders fi k)
  (or (get fi k)
      (let ((t (table))) (put! fi k t) t)))

(define (mark-holder fi slot k)
  (if (not (get (holders fi k) slot))
      (do (put! (holders fi k) slot #t) (touch-rec fi))))

; A constructor carries its operands. A lookup can carry any cell or escape
; from its container unless its exact field is known.
(define CARRIERS (tag-set '("list" "assoc" "conj" "copy" "list*")))

; A field projected through an unfolded producer belongs to its caller
; only if the producer returns a constant or an unchanged formal there.
; Never interpret a callee-local slot number in the caller's environment.
; Follow the acyclic call graph only. Unknown fields keep the carrier.
(define (project-field base index fi)
  (let ((t (get base 1)))
    (cond ((and (= t "prim") (= (get base 2) "list") (<= index (- (len base) 2)))
           (get base (+ index 2)))
          ((and (= t "call") (st? base) (get SITE base))
           (let ((g (get SITE base)))
             (if (not (same-scc? fi g))
                 (let ((result (field-source (get g "core") g))
                       (field (project-field result index g)))
                   (if field
                       (let ((v (field-source field g)) (tag (get v 1)))
                         (cond ((= tag "const") v)
                               ((and (= tag "var") (<= (get v 2) (get g "nparams"))
                                     (not (get (get g "assigned") (get v 2))))
                                (get base (+ (get v 2) 2)))))))))))))

; Follow immutable aliases and exact projections. Initializers only refer
; to earlier bindings. The query tracks provenance and never rewrites code.
(define (field-source e fi)
  (let ((t (get e 1)))
    (cond ((= t "var")
           (let ((slot (get e 2)))
             (let ((init (get (get fi "initializers") slot)))
               (if (and init (not (get (get fi "assigned") slot)) (not (written? fi slot)))
                   (field-source init fi) e))))
          ((and (= t "let") (st? e)) (field-source (get e 4) fi))
          ((get-chain? e)
           (let ((key (get e 4)))
             (if (and (= (get key 1) "const") (= (kind (get key 2)) "int") (> (get key 2) 0))
                 (let ((field (project-field (field-source (get e 3) fi) (get key 2) fi)))
                   (if field (field-source field fi) e))
                 e)))
          (else e))))

; A truthy left operand can be the result of or, including a cell
; or escape. Only a falsey value short-circuits and. The condition
; of an if is never returned by the conditional itself.
(define (result-start tag) (if (= tag "or") 2 3))

; Normal completion forwards a single child's value through these forms.
; Both the forward holder analysis and backward boxing demand follow it.
(define (value-tail e t)
  (cond ((= t "do") (get e (len e)))
        ((or (= t "let") (= t "cell") (= t "steal") (= t "esc") (= t "letv")) (get e 4))
        ((= t "letvc") (get e 5))
        ((or (= t "at") (= t "va")) (get e 3))))

; Whether e's value may hold a cell (k "cell") or an escape (k "esc").
(define (holds? e fi k)
  (let ((t (get e 1)) (tail (value-tail e t)))
    (cond (tail (holds? tail fi k))
          ((= t "var") (get (holders fi k) (get e 2)))
          ((get-chain? e)
           (let ((field (field-source e fi)))
             (holds? (if (= field e) (get e 3) field) fi k)))
          ((= t "prim") (and (get CARRIERS (get e 2)) (holds-from? e 3 fi k)))
          ((or (= t "if") (= t "and") (= t "or")) (holds-from? e (result-start t) fi k))
          ((= t "call") (and (get SITE e) (get (holders (get SITE e) k) "res")))
          (else #f))))

(define (holds-from? e i fi k)
  (fold-from e i (fn (c r) (or r (and (pair? c) (holds? c fi k)))) #f))

; A memoized callee is emitted as a separate function with its own lexical
; scope. A cell or escape from the caller must cross that boundary as a
; runtime argument, even when an unfolded helper forwarded it unchanged.
(define (lifted e fi consumer)
  (lifted-kind e fi "cell" consumer)
  (lifted-kind e fi "esc" consumer))

(define (lifted-kind e fi k consumer)
  (if (and (st? e) (holds? e fi k)) (box e fi k consumer)))

; Carry the consuming term through branches for the first boxing diagnostic.
; Makes what e holds of kind k run-time objects: the slot of a cell or escape, or of a variable
; holding one, dynamic; a structure carrying one built at run time; a call's result in the callee.
(define (box e fi k consumer)
  (let ((t (get e 1)) (tail (value-tail e t)))
    (cond (tail (lifted-kind tail fi k consumer))
          ((= t "var") (raise fi (get e 2) #t "boxed" (list e consumer) fi))
          ((= t "prim") (mark NFORCED e))
          ((or (= t "if") (= t "and") (= t "or"))
           (each-from e (result-start t) (fn (c) (lifted-kind c fi k consumer))))
          ((and (= t "call") (get SITE e)) (mark-callee (get SITE e) "res-boxed")))))


; A target is the escape itself, including a forwarded parameter or alias.
; An aggregate containing an escape may still have a static lexical layout.
(define (mark-holds fi dest slot e)
  (if (and (= (get e 1) "var") (get (holders fi "target") (get e 2)))
      (mark-holder dest slot "target"))
  (if (holds? e fi "cell") (mark-holder dest slot "cell"))
  (if (holds? e fi "esc") (mark-holder dest slot "esc")))

; The flow through term e of fi: which slots hold cells or escapes, and which static ones are lifted.
(define (cell-flow e fi)
  (let ((t (get e 1)) (d (not (st? e))))
    (if d (let ((tail (value-tail e t))) (if tail (lifted tail fi e))))
    (cond ((or (= t "cell") (= t "steal")) (mark-holder fi (get e 2) "cell") (if (= t "cell") (lifted (get e 3) fi e)))
          ((= t "esc") (mark-holder fi (get e 3) "esc") (mark-holder fi (get e 3) "target")
                       (if (dyn? fi (get e 3)) (box-outer-escapes (get e 4) fi)))
          ((or (= t "fn") (= t "fnc"))
           (do (box-outer-escapes e fi)
               (lifted (get e (if (= t "fn") 3 5)) fi e)))
          ((or (= t "letv") (cell-binding? t) (iterator-binding? t))
           (each-binding-input e (fn (input) (lifted input fi e))))
          ((or (= t "let") (= t "set")) (mark-holds fi fi (get e 2) (get e 3))
                                        (if (dyn? fi (get e 2)) (lifted (get e 3) fi e)))
          ((and (= t "call") (get SITE e))
           (call-cell-flow e fi (get SITE e) 3))

          ((or (= t "prim") (= t "throw*") (= t "dcall"))
           (if d (each-from e (if (= t "dcall") 2 3) (fn (c) (lifted c fi e)))))
          ((or (= t "if") (= t "and") (= t "or"))
           (if d (each-from e (result-start t) (fn (c) (lifted c fi e)))))
          ((or (= t "cset") (= t "throw") (= t "gset")) (lifted (get e (len e)) fi e)))
    (if (not (= t "const")) (each-from e 2 (fn (c) (if (pair? c) (cell-flow c fi)))))))

(define (call-cell-flow e fi g i)
  (if (<= i (len e))
      (do (mark-holds fi g (- i 2) (get e i))
          (if (or (dyn? g (- i 2)) (get MEMO e)) (lifted (get e i) fi e))
          (call-cell-flow e fi g (+ i 1)))))


; Only throws targeting an escape outside this term cross a runtime boundary.
; Collect all local targets before visiting throws, independent of child order.
(define (box-outer-escapes e fi)
  (escapes-thrown e (escapes-made e (list)) fi))

(define (escapes-made e out)
  (cond ((or (not (pair? e)) (= (get e 1) "const")) out)
        (else (fold-from e 2 escapes-made (if (= (get e 1) "esc") (assoc out (get e 3) #t) out)))))

(define (escapes-thrown e inner fi)
  (if (pair? e)
      (let ((t (get e 1)))
        ; An unfolded helper can throw through a forwarded target. Its throw
        ; is outside this syntax tree, but the capture of the target is here.
        (if (and (or (= t "throw") (= t "throw*") (and (= t "var") (get (holders fi "target") (get e 2))))
                 (not (get inner (get e 2))))
            (raise fi (get e 2) #t "escape" e fi))
        (if (not (= t "const")) (each-from e 2 (fn (c) (escapes-thrown c inner fi)))))))

; A function's result: a cell in it marks the function; a residual result is lifted.
(define (fn-cell-flow fi)
  (let ((body (get fi "core")))
    (cell-flow body fi)
    (mark-holds fi fi "res" body)
    (if (or (get fi "memoized") (get fi "res-boxed") (residual-result? fi))
        (lifted body fi nil))))

(define (an-fn-body fi)
  (if (and (an (get fi "core") fi 0) (not (get fi "res")))
      (do (put! fi "res" #t)
          (set! CHANGED #t))))

; ---- the call graph ----

; Kosaraju's algorithm. Resolve each reachable definition on first visit.
; The traversal carries the visited names, reverse edges and finishing
; order. Read the order from the end to visit the last finisher first.
(define (graph-visit name seen parents order)
  (graph-edges name (prepare-function name) 1 (assoc seen name #t) parents order))

(define (graph-edges name calls i seen parents order)
  (if (> i (len calls)) (list seen parents (conj order name))
      (let ((to (get calls i))
            (rev (assoc parents to (conj (or (get parents to) (list)) name))))
        (if (get seen to)
            (graph-edges name calls (+ i 1) seen rev order)
            (let ((next (graph-visit to seen rev order)))
              (graph-edges name calls (+ i 1) (get next 1) (get next 2) (get next 3)))))))

; In reverse finishing order a reverse walk can add only members of the
; same component. Previously labeled nodes terminate the walk.
(define (component-walk parents names i root labels)
  (if (> i (len names)) labels
      (let ((name (get names i)))
        (component-walk parents names (+ i 1) root
          (if (get labels name) labels
              (component-walk parents (or (get parents name) (list)) 1 root (assoc labels name root)))))))

(define (component-labels parents order i labels)
  (if (= i 0) labels
      (let ((name (get order i)))
        (component-labels parents order (- i 1)
          (if (get labels name) labels
              (component-walk parents (or (get parents name) (list)) 1 name (assoc labels name name)))))))

(define (reachable entry)
  (let ((graph (graph-visit entry (list) (list) (list))) (order (get graph 3)))
    (set! COMPONENTS (component-labels (get graph 2) order (len order) (list)))
    order))

; ---- annotation ----

(define (st? e) (not (get NBT e)))
(define (annot e fi) (stamp ((get AT (get e 1)) e fi)))

; Each two-level node and function record is named by its program's entry and its number: the
; static key of a memoized call reads a node by its name (mix-memo.qc's memo-point), not its contents.
(define NODES 0)
(define NODE-PREFIX nil)

(define (stamp t)
  (set! NODES (+ NODES 1))
  (put! t "id" (.. NODE-PREFIX NODES))
  t)

(define (at-from out e i fi)
  (fold-from e i (fn (c o) (conj o (annot c fi))) out))

(define (at-mixed e fi static-tag mixed-tag dyn-tag)
  (at-from (list (cond ((not (st? (get e 2))) dyn-tag) ((st? e) static-tag) (else mixed-tag))) e 2 fi))

(define (slot-flags fi slots key)
  (let ((facts (get fi key)))
    (fold-from slots 1 (fn (s flags) (conj flags (if (get facts s) #t #f))) (list))))

(define (at-let e fi)
  (let ((slot (get e 2)) (assigned (if (get (get fi "assigned") (get e 2)) #t #f)))
    (if (dyn? fi slot)
        (list "LETD" slot (annot (get e 3) fi) (annot (get e 4) fi) assigned)
        (list (if (st? e) "LET" "LETS") slot (annot (get e 3) fi) (annot (get e 4) fi)))))

; The memoized variants, by division key (f@SD..): one memoized variant is residual, not every
; variant of its function.
(define MEMO-TARGETS nil)

(define (at-call e fi)
  (let ((g (get (get SITE e) "canon")))
    (if (not (get g "annotated")) (do (put! g "annotated" #t) (push ANNOTATED g)))
    (if (get MEMO e) (put! MEMO-TARGETS (division-key g) #t))
    (at-from (list (cond ((get MEMO e) "MEMO") ((st? e) "CALL") (else "UNF")) (get g "rec")) e 3 fi)))

(define (at-prim e fi)
  (let ((n (- (len e) 2)) (op (get e 2)))
    (at-from (list (cond ((not (st? e)) "PD") ((get N-ARY op) "PN") ((= n 1) "P1") ((= n 2) "P2") ((= n 3) "P3") (else "PN")) op)
             e 3 fi)))

; A dynamic cell slot is a run-time box (mix-prelude.qc's one-slot table): made by (list init),
; read by (get c 1), written by (put! c 1 v).
(define (box-op op slot args fi)
  (let ((n (prepend "prim" (prepend op (prepend (list "var" slot) (prepend (list "const" 1) args))))))
    (put! NBT n #t)
    (at-prim n fi)))

(define AT
  (record-of (list
    "const" (fn (e fi) (list "K" (get e 2)))
    "var" (fn (e fi) (list (if (dyn? fi (get e 2)) "DV" "V") (get e 2)))
    "glob" (fn (e fi) (list "G" (get e 2)))
    "ext" (fn (e fi) (list "GGET" (list "K" (get e 2))))
    "if" (fn (e fi) (at-mixed e fi "IF" "IFS" "IFD"))
    "do" (fn (e fi) (at-from (list (if (st? e) "DO" "DOD")) e 2 fi))
    "let" at-let
    "set" (fn (e fi) (list (if (dyn? fi (get e 2)) "SETD" "SET") (get e 2) (annot (get e 3) fi)))
    "while" (fn (e fi) (at-mixed e fi "WHILE" "WHILES" "WHILED"))
    "call" at-call
    "prim" at-prim
    "fn" (fn (e fi) (list "FN" (get e 2) (slot-flags fi (get e 2) "assigned") (annot (get e 3) fi) (get e 4)))
    "letvc" (fn (e fi) (list "LETVC" (get e 2) (annot (get e 3) fi) (annot (get e 4) fi) (annot (get e 5) fi)))
    "forinc" (fn (e fi) (at-from (list "FORINC" (get e 2)) e 3 fi))
    "fnc" (fn (e fi) (list "FNC" (get e 2) (annot (get e 3) fi) (get e 4) (annot (get e 5) fi)))
    "dcall" (fn (e fi) (at-from (list "DCALL") e 2 fi))
    "and" (fn (e fi) (at-mixed e fi "AND" "ANDS" "ANDD"))
    "or" (fn (e fi) (at-mixed e fi "OR" "ORS" "ORD"))
    "cell" (fn (e fi) (list (if (dyn? fi (get e 2)) "CELLD" "CELL") (get e 2) (annot (get e 3) fi) (annot (get e 4) fi) (annot (get e 5) fi) (annot (get e 6) fi)))
    "steal" (fn (e fi) (list (if (dyn? fi (get e 2)) "STEALD" "STEAL") (get e 2) (get e 3) (annot (get e 4) fi) (annot (get e 5) fi) (annot (get e 6) fi)))
    "cget" (fn (e fi) (if (dyn? fi (get e 2)) (box-op "get" (get e 2) (list) fi) (list "CGET" (get e 2))))
    "cset" (fn (e fi) (if (dyn? fi (get e 2)) (box-op "put!" (get e 2) (list (get e 3)) fi) (list "CSET" (get e 2) (annot (get e 3) fi))))
    "for" (fn (e fi) (conj (at-from (list "FOR" (get e 2)) e 3 fi) (if (get (get fi "assigned") (get e 2)) #t #f)))
    "at" (fn (e fi) (if (st? e) (annot (get e 3) fi) (list "ATL" (annot (get e 2) fi) (annot (get e 3) fi))))
    "loop" (fn (e fi) (list "WHILED" (annot (get e 2) fi) (annot (get e 3) fi)))
    "forin" (fn (e fi) (at-from (list "FORIN" (get e 2)) e 3 fi))
    "letv" (fn (e fi) (list "LETV" (get e 2) (annot (get e 3) fi) (annot (get e 4) fi)))
    "va" (fn (e fi) (list "VA" (get e 2) (annot (get e 3) fi)))
    "vaview" (fn (e fi) (at-from (list "VAVIEW" (get e 2) (get e 3)) e 4 fi))
    "throw*" (fn (e fi) (at-from (list (if (dyn? fi (get e 2)) "THROWSD" "THROWS") (get e 2)) e 3 fi))
    "esc" (fn (e fi) (list (if (dyn? fi (get e 3)) "ESCD" "ESC") (get e 2) (get e 3) (annot (get e 4) fi)))
    "throw" (fn (e fi) (list (if (dyn? fi (get e 2)) "THROWD" "THROW") (get e 2) (annot (get e 3) fi)))
    "gget" (fn (e fi) (list "GGET" (annot (get e 2) fi)))
    "gset" (fn (e fi) (list "GSET" (annot (get e 2) fi) (annot (get e 3) fi))))))

(define (parameter-slots n i slots)
  (if (> i n) slots (parameter-slots n (+ i 1) (conj slots i))))

; The two-level function record of fi (mix-spec.qc's F- fields); its body is annotated later.
(define (fn-record fi)
  (let ((slots (parameter-slots (get fi "nparams") 1 (list))))
    (list (get fi "name") slots (slot-flags fi slots "bt") nil
          (slot-flags fi slots "assigned"))))

; ---- the analysis ----

; A visit can append more work. Read the queue length at every step.
(define (visit-queue items i visit)
  (if (<= i (len items))
      (do (visit (get items i)) (visit-queue items (+ i 1) visit))))

(define (each-fn names f)
  (visit-queue names 1 (fn (name) (f (get FNS name)))))

(define (apply-division fi division i)
  (if (<= i (len division))
      (do (raise fi i (get division i) "division" (list "var" i) fi)
          (apply-division fi division (+ i 1)))))

; Annotation can discover a memo target after its body was processed.
; Gather residual functions only after the queue closes, in discovery order.
(define (residual-functions items i memo)
  (if (> i (len items)) memo
      (let ((g (get items i)))
        (residual-functions items (+ i 1)
          (if (get MEMO-TARGETS (division-key g)) (conj memo (get g "rec")) memo)))))

; ---- binding-time declarations (BT-SIGS, mix-resolve.qc) ----
; Checked, not enforced: after the fixpoint, a parameter declared S that is dynamic is a violation.
; Each violation is a line "function.param <- caller: argument" (the function and caller by name,
; the argument term as text), or "function.param <- (its body)" when no call passes it dynamic (a
; set! under dynamic control, a cell, an escape). BT-VIOLATIONS lists them in analysis order, one per
; function, parameter, caller and argument: a static-path variant takes precedence.
(define BT-VIOLATIONS "")

; Collect the final call edges before classifying violations. The slot's
; first cause explains when it became dynamic, but other callers can reach
; the same division with a different cause. Keep every caller's argument.
; (diagnostics, parameters hit by calls, incoming edges)
(define (bt-note report key line reason)
  (assoc report 1 (conj (get report 1) (list key line reason))))

(define (bt-edge report node reason)
  (assoc report 3 (list node reason (get report 3))))

(define (bt-declared-s? g k)
  (let ((sig (declared "BT-SIGS" (get g "base"))))
    (and sig (= (get sig (+ k 1)) "S"))))

; A result escaping the whole function has no consuming expression.
(define (bt-consumer e)
  (cond ((not e) "function result")
        ((= (get e 1) "if") (.. "(if " (bt-show (get e 2) 1) " ...)"))
        (else (bt-show e 2))))

; A term as text, abbreviated to `depth` levels of operations.
(define (bt-show a depth)
  (let ((t (get a 1)))
    (cond ((= t "const") (let ((v (get a 2)))
                           (cond ((= v nil) "nil") ((= v #t) "#t") ((= v #f) "#f")
                                 ((= (kind v) "table") "<table>") (else (.. "" v)))))
          ((= t "var") (or (get a "name") (.. "#" (get a 2))))
          ((or (= t "glob") (= t "ext")) (get a 2))
          ((or (= t "prim") (= t "call"))
           (if (<= depth 0) (.. "(" (get a 2) " ...)") (.. "(" (get a 2) (bt-args a 3 (- depth 1)) ")")))
          (else (.. "<" t ">")))))

(define (bt-args a i depth)
  (if (> i (len a))
      ""
      (.. " " (bt-show (get a i) depth) (bt-args a (+ i 1) depth))))

; A call's arguments that make its callee's declared-S parameter dynamic: a dynamic argument, or
; (in a memoized call) one that is not bounded and so is generalized.
(define (bt-call e fi h k report)
  (if (> k (get h "nparams")) report
      (let ((a (get e (+ k 2))))
        (bt-call e fi h (+ k 1)
          (if (and (dyn? h k) (or (get NBT a) (and (get MEMO e) (not (bounded-arg? a fi)))))
              (let ((node (.. (get h "name") "/" k)) (reason (arg-cause e k fi)))
                (let ((next (bt-edge report node reason)))
                  (if (bt-declared-s? h k)
                      (let ((suffix (.. "." (get (get h "params") (+ k 1)) " <- ")) (arg (.. ": " (bt-show a 2))))
                        (bt-note (assoc next 2 (assoc (get report 2) node #t))
                                 (.. (get h "base") suffix (get fi "base") arg)
                                 (.. (get h "name") suffix (get fi "name") arg) reason))
                      next)))
              report)))))

(define (bt-calls e fi report)
  (if (or (not (pair? e)) (= (get e 1) "const")) report
      (fold-from e 2 (fn (c r) (bt-calls c fi r))
        (if (and (= (get e 1) "call") (get SITE e))
            (bt-call e fi (get SITE e) 1 report) report))))

(define (bt-body g entry k report)
  (if (> k (get g "nparams")) report
      (bt-body g entry (+ k 1)
        (if (and (bt-declared-s? g k) (dyn? g k) (not (get (get report 2) (.. (get g "name") "/" k))))
            (let ((suffix (.. "." (get (get g "params") (+ k 1)) " <- " (if (= g entry) "(the division)" "(its body)"))))
              (bt-note report (.. (get g "base") suffix) (.. (get g "name") suffix)
                       (list "body" (.. (get g "name") "/" k))))
            report))))

(define (bt-sig-error report message)
  (bt-note report message message (list "signature" nil "" "BT-SIGS")))

; Lookup uses the final row, so a conflicting earlier declaration must be reported.
(define (bt-sig-shape sig report)
  (let ((name (get sig 1)) (f (get FNS name))
        (checked (if (same-point? sig (declared "BT-SIGS" name)) report
                     (bt-sig-error report (.. "BT-SIGS: conflicting declarations for " name)))))
    (bt-sig-entries sig 2
      (cond ((not f) (bt-sig-error checked (.. "BT-SIGS: no function " name)))
            ((not (= (len sig) (len (get f "params"))))
             (bt-sig-error checked (.. "BT-SIGS: " name " declares " (- (len sig) 1) " parameters, has " (- (len (get f "params")) 1))))
            (else checked)))))

(define (bt-sig-entries sig k report)
  (if (> k (len sig)) report
      (bt-sig-entries sig (+ k 1)
        (if (or (= (get sig k) "S") (= (get sig k) "D")) report
            (bt-sig-error report (.. "BT-SIGS: " (get sig 1) " entry " (- k 1) " is not S or D"))))))

(define (bt-signatures i report)
  (if (> i (len (bt-declarations))) report
      (bt-signatures (+ i 1) (bt-sig-shape (get (bt-declarations) i) report))))

; Finish every caller before attributing unmatched parameters to their bodies.
(define (bt-functions i entry report)
  (if (> i (len LIVE)) report
      (let ((g (get FNS (get LIVE i))))
        (bt-functions (+ i 1) entry
          (if entry (bt-body g entry 1 report) (bt-calls (get g "core") g report))))))

(define (bt-check entry)
  (let ((empty (list (list) (list) nil))
        (report (if (= (len (bt-declarations)) 0) empty
                    (bt-signatures 1 (bt-functions 1 entry (bt-functions 1 nil empty)))))
        (notes (get report 1))
        (roots (if (> (len notes) 0) (bt-propagate (get report 3) (get report 3) (list) #f) (list)))
        (rows (bt-rows notes roots 1 (list) (list)))
        (out (bt-render (get rows 1) (get rows 2) 1 "" "")))
    (set! BT-VIOLATIONS (get out 1))
    (set! BT-ROOTS (get out 2))))

; A text exemption requires every incoming path to be text. Each round
; can replace a text origin with a static witness at most once per slot.
; This also reaches callers that forward through unannotated functions.
(define (bt-propagate edges edge roots changed)
  (if (not edge)
      (if changed (bt-propagate edges edges roots #f) roots)
      (let ((node (get edge 1)) (rest (get edge 3)))
        (if (and (not (get roots node)) (get REASON node)
                 (bt-text-root? (bt-follow (get REASON node) roots (list))))
            (let ((r (bt-follow (get edge 2) roots (list))))
              (if (bt-text-root? r)
                  (bt-propagate edges rest roots changed)
                  (bt-propagate edges rest (assoc roots node r) #t)))
            (bt-propagate edges rest roots changed)))))

(define (bt-follow r roots seen)
  (let ((node (get r 2)))
    (cond ((not node) r)
          ((get roots node) (get roots node))
          ((not (get REASON node)) (list "unknown" nil "" node))
          ((get seen node) (list "cycle" nil (get r 3) (get r 4)))
          (else (bt-follow (get REASON node) roots (assoc seen node #t))))))

; Keep the original display order and one row per contract. When two
; variants share a row, keep the static witness and its matching line.
(define (bt-rows notes roots i order rows)
  (if (> i (len notes)) (list order rows)
      (let ((note (get notes i)) (key (get note 1))
            (old (get rows key)) (r (bt-follow (get note 3) roots (list))))
        (bt-rows notes roots (+ i 1) (if old order (conj order key))
          (if (or (not old) (and (bt-text-root? (get old 2)) (not (bt-text-root? r))))
              (assoc rows key (list (get note 2) r)) rows)))))

(define (bt-render order rows i lines causes)
  (if (> i (len order)) (list lines causes)
      (let ((row (get rows (get order i))))
        (bt-render order rows (+ i 1) (.. lines (get row 1) "\n") (.. causes (bt-root-line (get row 2)))))))

; Only direct eval consumes its argument as program text. Reading an ordinary
; argument (including a property key) must not exempt its downstream uses.
(define (bt-text-root? r)
  (and (= (get r 1) "intrinsic")
       (or (= (get r 3) "js-parse")
           (and (= (get r 3) "es-arg") (= (get r 4) "ji-direct-eval")))))

; One line per violation: its root's function, reason, term and class: "text" (dynamic program
; text, legitimately dynamic) or "static" (the law counts these: they must reach 0).
(define (bt-root-line r)
  (.. (get r 4) "\t" (get r 1) "\t" (get r 3) "\t" (if (bt-text-root? r) "text" "static") "\n"))

(define (bt-violations-text) BT-VIOLATIONS)

; The fixpoint is a worklist over the live functions. A walk reads the state of its own function, of
; the variants its call terms go to (SITE), and the GEN and some-dyn tables of the names it calls. So a
; change to a function's state dirties the function and the callers that reach it (its "callers");
; a change to a name's GEN or some-dyn dirties every variant of the name. A walk of a clean function
; would change nothing, so the passes walk only dirty functions, in LIVE order: the same transitions
; in the same order as the full round-robin sweep.
(define DIRTY-A (table))
(define DIRTY-B (table))
; Base name -> its variants (LIVE).
(define VARS nil)

(define (dirty-key! key)
  (do (put! DIRTY-A key #t) (put! DIRTY-B key #t)))

; A variant's callers: the functions whose call terms go to it (recorded when they go).
(define (touch-rec g)
  (do (dirty-key! (get g "name")) (visit-queue (get g "callers") 1 (fn (c) (dirty-key! (get c "name"))))))

(define (touch-name n) (visit-queue (or (get VARS n) (list)) 1 touch-rec))

; A call term now goes to g: its walker is g's caller.
(define (register-call e fi g)
  (let ((old (get SITE e)))
    (if (or (not old) (not (= (get old "name") (get g "name"))))
        (do (put! SITE e g) (push (get g "callers") fi)))))

; A mark on a callee's table, or a call's res-boxed: the callee's state changed.
(define (mark-callee g k)
  (if (not (get g k))
      (do (put! g k #t) (touch-rec g))))

(define (go-live! g key)
  (do (put! g "callers" (list))
      (push LIVE key)
      (put! VARS (get g "base") (conj (or (get VARS (get g "base")) (list)) g))
      (dirty-key! key)))

; One pass: the dirty functions of `keys` in order. A walk that changed its own state touches it.
(define (pass keys dirty visit i)
  (if (<= i (len keys))
      (let ((key (get keys i)))
        (if (get dirty key)
            (do (put! dirty key #f)
                (set! CHANGED #f)
                (visit (get FNS key))
                (if CHANGED (touch-rec (get FNS key)))))
        (pass keys dirty visit (+ i 1)))))

(define (dirty-left? keys i)
  (and (<= i (len keys))
       (or (get DIRTY-A (get keys i)) (get DIRTY-B (get keys i)) (dirty-left? keys (+ i 1)))))

(define (analyze-round)
  (pass LIVE DIRTY-A an-fn-body 1)
  (pass LIVE DIRTY-B fn-cell-flow 1)
  (if (dirty-left? LIVE 1) (analyze-round)))

; The two-level program of `prog` for entry function `entry` with `division` (a list: #t for
; each dynamic parameter): (entry record, memoized records).
(define (bta prog entry division)
  (collect prog)
  (if (not (get FNS entry)) (bta-error (.. "no function " entry)))
  (set! NBT (table))
  (set! MEMO (table))
  (set! NFORCED (table))
  (set! MEMO-TARGETS (table))
  (set! REASON (table))
  (set! VARIANTS (table))
  (set! SITE (table))
  (set! VARS (table))
  (let ((names (reachable entry)) (fi (get FNS entry)))
    (set! GEN (table))
    (walked-params names)
    (set! LIVE (list))
    (go-live! fi entry)
    ; The entry returns to a runtime caller even when every argument is static.
    (mark-callee fi "res-boxed")
    (apply-division fi division 1)
    (put! VARIANTS (.. entry "@" (pattern division)) fi)
    (analyze-round)
    (bt-check fi)
    (set! NODES 0)
    (set! NODE-PREFIX (.. entry "#"))
    (let ((final (table)))
      (each-fn LIVE (fn (g) (let ((k (division-key g)))
                              (if (not (get final k)) (do (put! final k g) (put! g "rec" (stamp (fn-record g)))))
                              (put! g "canon" (get final k))))))
    (set! ANNOTATED (list fi))
    (put! fi "annotated" #t)
    (visit-queue ANNOTATED 1 (fn (g) (put! (get g "rec") F-BODY (annot (get g "core") g))))
    (let ((rec (get fi "rec")))
      (list rec (residual-functions ANNOTATED 2 (list rec))))))

; mix: the residual program of `prog` specialized to the static arguments `svals` of `entry`.
(define (mix prog entry division svals prefix)
  (specialize (bta prog entry division) svals prefix))
