;; legacy: mutates
; mix-bta.qc: the binding-time analysis (JGS 1993, chapter 5) and the annotation of core terms
; (mix-resolve.qc) as the two-level program mix-spec.qc specializes. Monovariant: one division
; per function, the least fixpoint of the program's binding-time constraints.
;
; A binding time is a boolean: #t dynamic. A term is static when its value and every effect it
; has are computable at specialization time. A set! makes its variable dynamic when a dynamic
; conditional, loop or fn lies between the variable's binding and the set! (the variable's
; dynamic level is lower than the set!'s).
;
; A call is memoized (residual, specialized per static arguments) when it is recursive (callee
; and caller in one strongly connected component of the call graph), lies under dynamic control
; in its caller and its callee is not STRUCTURAL; every other call unfolds. A memoized call's
; static argument that is neither a constant, a part of a static value (get) nor the callee's
; own parameter passed on is generalized: its parameter becomes dynamic, so a program point has
; finitely many static variants.

(define CHANGED #f)
; Per core term: its binding time, and whether a call term is memoized.
(define NBT nil)
(define MEMO nil)
; Function name -> the set of function names its calls reach.
(define REACH nil)

(define (dyn? fi slot) (if (get (get fi "bt") slot) #t #f))

(define (raise fi slot d)
  (if (and d (not (dyn? fi slot)))
      (do (put! (get fi "bt") slot #t)
          (set! CHANGED #t))))

(define (level dl d) (if d (+ dl 1) dl))

(define (an e fi dl)
  (let ((d ((get AN (get e 1)) e fi dl)))
    (put! NBT e d)
    d))

(define (an-from e i fi dl)
  (let ((d #f))
    (while (<= i (len e))
      (if (an (get e i) fi dl) (set! d #t))
      (set! i (+ i 1)))
    d))

(define (an-if e fi dl)
  (let ((c (an (get e 2) fi dl)))
    (let ((t (an (get e 3) fi (level dl c))) (f (an (get e 4) fi (level dl c))))
      (or c t f))))

(define (an-let e fi dl)
  (if (written? fi (get e 2)) (force (get e 3) fi))
  (let ((i (an (get e 3) fi dl)))
    (raise fi (get e 2) i)
    (put! (get fi "dlv") (get e 2) dl)
    (let ((b (an (get e 4) fi dl)))
      (or i b (dyn? fi (get e 2))))))

(define (an-set e fi dl)
  (if (written? fi (get e 2)) (force (get e 3) fi))
  (let ((x (an (get e 3) fi dl)) (slot (get e 2)))
    (put! (get fi "assigned") slot #t)
    (raise fi slot (or x (> dl (or (get (get fi "dlv") slot) 0))))
    (dyn? fi slot)))

; A constant test is a loop only an escape ends: dynamic, never unrolled.
(define (an-while e fi dl)
  (let ((c (or (an (get e 2) fi dl) (= (get (get e 2) 1) "const"))))
    (or (an (get e 3) fi (level dl c)) c)))

(define (an-logic e fi dl)
  (let ((a (an (get e 2) fi dl)))
    (or (an (get e 3) fi (level dl a)) a)))

; A table something writes (put!) is dynamic: (table) always, a (list ...) that is written, the
; variable holding one (and so what it is bound or set to, or passed as) and the value it was
; read from. (A static table a function returns and its caller writes fails as residual.)
(define NFORCED nil)

(define (mark t k)
  (if (not (get t k))
      (do (put! t k #t)
          (set! CHANGED #t))))

(define (force e fi)
  (let ((t (get e 1)))
    (cond ((= t "var") (raise fi (get e 2) #t) (mark (get fi "written") (get e 2)))
          ((and (= t "prim") (= (get e 2) "get")) (force (get e 3) fi))
          ((and (= t "prim") (= (get e 2) "list")) (mark NFORCED e))
          ((= t "if") (force (get e 3) fi) (force (get e 4) fi))
          ((or (= t "let") (= t "cell") (= t "steal")) (force (get e 4) fi))
          ((= t "do") (force (get e (len e)) fi)))))

(define (written? fi slot) (get (get fi "written") slot))

; A new table is residual; a stable fact folds when residual, under its dependency.
(define ALWAYS-DYNAMIC (tag-set '("table" "stable" "stable-field" "method" "call*" "list*")))

(define (an-prim e fi dl)
  (let ((d (an-from e 3 fi dl)))
    (cond ((= (get e 2) "put!") (force (get e 3) fi) #t)
          ((get ALWAYS-DYNAMIC (get e 2)) #t)
          (else (or d (get NFORCED e) #f)))))

(define (an-fn e fi dl)
  (let ((slots (get e 2)) (i 1))
    (while (<= i (len slots))
      (raise fi (get slots i) #t)
      (put! (get fi "dlv") (get slots i) (+ dl 1))
      (set! i (+ i 1)))
    (an (get e 3) fi (+ dl 1))
    #t))

; The parameter list is static; the slot of the cells static, set at the body's level.
(define (an-fnc e fi dl)
  (an-params e fi dl)
  (put! (get fi "dlv") (get e 2) (+ dl 1))
  (an (get e 5) fi (+ dl 1))
  #t)

(define (an-params e fi dl) (if (an (get e 3) fi dl) (bta-error "a parameter list is dynamic")))

(define (an-letvc e fi dl)
  (an-params e fi dl)
  (an (get e 4) fi dl)
  (put! (get fi "dlv") (get e 2) dl)
  (an (get e 5) fi dl)
  #t)

(define (an-forinc e fi dl)
  (an-params e fi dl)
  (an (get e 4) fi dl)
  (an (get e 5) fi dl)
  (an (get e 6) fi dl)
  (put! (get fi "dlv") (get e 2) (+ dl 1))
  (an (get e 7) fi (+ dl 1))
  #t)

(define (an-cell e fi dl)
  (an (get e 5) fi dl)
  (an (get e 6) fi dl)
  (an (get e 3) fi dl)
  (put! (get fi "dlv") (get e 2) dl)
  (an (get e 4) fi dl)
  #t)

(define (any-dyn-param g)
  (let ((d #f) (i 1))
    (while (<= i (get g "nparams"))
      (if (dyn? g i) (set! d #t))
      (set! i (+ i 1)))
    d))

(define (same-scc? f g)
  (and (get (get REACH (get f "name")) (get g "name")) (get (get REACH (get g "name")) (get f "name"))))

(define (an-call e fi dl)
  (let ((g (get FNS (get e 2))) (i 3))
    (if (not (= (- (len e) 2) (get g "nparams"))) (bta-error (.. "wrong argument count to " (get e 2))))
    (while (<= i (len e))
      (if (written? g (- i 2)) (force (get e i) fi))
      (raise g (- i 2) (an (get e i) fi dl))
      (set! i (+ i 1)))
    (let ((memo (and (not (get STRUCT (get g "name")))
                     (or (and (> dl 0) (same-scc? fi g)) (shared-helper? g) (get MEMOIZE (get g "name"))))))
      (put! MEMO e memo)
      (if memo (generalize e fi g))
      (or memo (get g "res") (any-dyn-param g)))))

; A shared helper: a function with a loop, every parameter dynamic, and no effect outside its own
; frame a residual function could not have (globals, escapes). Its call is memoized: one residual
; function serves every site, instead of its loop unfolded at each (it has no static argument to
; specialize, so unfolding only copies it).
(define (shared-helper? g)
  (and (get g "helper") (> (get g "nparams") 0) (all-dyn-params g)))

(define (all-dyn-params g)
  (let ((d #t) (i 1))
    (while (<= i (get g "nparams"))
      (if (not (dyn? g i)) (set! d #f))
      (set! i (+ i 1)))
    d))

(define LOOPS (tag-set '("while" "for" "loop" "forin" "forinc")))
(define NONLOCAL (tag-set '("gget" "gset" "throw" "throw*" "esc" "fn" "fnc")))

; Whether core term e has a loop (into #t at "loop") and no non-local effect (into #t at
; "nonlocal"), recorded in `seen`.
(define (scan-helper e seen)
  (if (pair? e)
      (let ((t (get e 1)) (i 2))
        (if (get LOOPS t) (put! seen "loop" #t))
        (if (get NONLOCAL t) (put! seen "nonlocal" #t))
        (if (not (= t "const"))
            (while (<= i (len e))
              (scan-helper (get e i) seen)
              (set! i (+ i 1)))))))

(define (helper? g)
  (let ((seen (table)))
    (scan-helper (get g "core") seen)
    (and (get seen "loop") (not (get seen "nonlocal")))))

(define (bounded-arg? a fi g i)
  (let ((t (get a 1)))
    (or (= t "const")
        (and (= t "prim") (= (get a 2) "get"))
        (and (= t "var") (= fi g) (= (get a 2) i)))))

(define (generalize e fi g)
  (let ((i 1))
    (while (<= i (get g "nparams"))
      (if (not (bounded-arg? (get e (+ i 2)) fi g i)) (raise g i #t))
      (set! i (+ i 1)))))

; The loop variable is dynamic, set at the body's level.
(define (an-for e fi dl)
  (an (get e 3) fi dl)
  (an (get e 4) fi dl)
  (an (get e 5) fi dl)
  (raise fi (get e 2) #t)
  (put! (get fi "dlv") (get e 2) (+ dl 1))
  (an (get e 6) fi (+ dl 1))
  #t)

; Variables a let-values or a forin binds: dynamic, set at level `dl`.
(define (an-slots slots fi dl)
  (let ((i 1))
    (while (<= i (len slots))
      (raise fi (get slots i) #t)
      (put! (get fi "dlv") (get slots i) dl)
      (set! i (+ i 1)))))

(define (an-forin e fi dl)
  (an (get e 3) fi dl)
  (an (get e 4) fi dl)
  (an (get e 5) fi dl)
  (an-slots (get e 2) fi (+ dl 1))
  (an (get e 6) fi (+ dl 1))
  #t)

(define AN (table))
(put! AN "const" (fn (e fi dl) #f))
(put! AN "var" (fn (e fi dl) (dyn? fi (get e 2))))
(put! AN "glob" (fn (e fi dl) #f))
(put! AN "ext" (fn (e fi dl) #t))
(put! AN "if" an-if)
(put! AN "do" (fn (e fi dl) (an-from e 2 fi dl)))
(put! AN "let" an-let)
(put! AN "set" an-set)
(put! AN "while" an-while)
(put! AN "for" an-for)
(put! AN "at" (fn (e fi dl) (an (get e 2) fi dl) (an (get e 3) fi dl)))
(put! AN "loop" (fn (e fi dl) (an (get e 2) fi dl) (an (get e 3) fi (+ dl 1)) #t))
(put! AN "forin" an-forin)
(put! AN "letv" (fn (e fi dl) (an (get e 3) fi dl) (an-slots (get e 2) fi dl) (an (get e 4) fi dl) #t))
(put! AN "va" (fn (e fi dl) (an (get e 3) fi dl) #t))
(put! AN "vaview" (fn (e fi dl) (an-from e 4 fi dl) #t))
(put! AN "throw*" (fn (e fi dl) (an-from e 3 fi dl) #t))
(put! AN "call" an-call)
(put! AN "prim" an-prim)
(put! AN "fn" an-fn)
(put! AN "fnc" an-fnc)
(put! AN "letvc" an-letvc)
(put! AN "forinc" an-forinc)
(put! AN "dcall" (fn (e fi dl) (an-from e 2 fi dl) #t))
(put! AN "and" an-logic)
(put! AN "or" an-logic)
(put! AN "cell" an-cell)
(put! AN "steal" (fn (e fi dl) (an (get e 5) fi dl) (an (get e 6) fi dl) (an (get e 4) fi dl) #t))
(put! AN "cget" (fn (e fi dl) #t))
(put! AN "cset" (fn (e fi dl) (an (get e 3) fi dl) #t))
(put! AN "esc" (fn (e fi dl) (an (get e 4) fi dl) #t))
(put! AN "throw" (fn (e fi dl) (an (get e 3) fi dl) #t))
(put! AN "gget" (fn (e fi dl) (an (get e 2) fi dl) #t))
(put! AN "gset" (fn (e fi dl) (an-from e 2 fi dl) #t))

(define (an-fn-body fi)
  (if (and (an (get fi "core") fi 0) (not (get fi "res")))
      (do (put! fi "res" #t)
          (set! CHANGED #t))))

; ---- the call graph ----

(define (reach-from name out)
  (let ((calls (get (get FNS name) "calls")) (i 1))
    (while (<= i (len calls))
      (if (not (get out (get calls i)))
          (do (put! out (get calls i) #t)
              (reach-from (get calls i) out)))
      (set! i (+ i 1)))
    out))

; The functions reachable from `entry`, resolved, in a list; REACH filled for each.
(define (reachable entry)
  (let ((out (list entry)) (i 1))
    (put! (get FNS entry) "listed" #t)
    (while (<= i (len out))
      (let ((fi (get FNS (get out i))) (j 1))
        (resolve-fn fi)
        (while (<= j (len (get fi "calls")))
          (let ((g (get FNS (get (get fi "calls") j))))
            (if (not (get g "listed"))
                (do (put! g "listed" #t)
                    (push out (get g "name")))))
          (set! j (+ j 1))))
      (set! i (+ i 1)))
    (set! REACH (table))
    (each-fn out (fn (fi) (put! REACH (get fi "name") (reach-from (get fi "name") (table)))))
    out))

; ---- annotation ----

(define (st? e) (not (get NBT e)))
(define (annot e fi) (stamp ((get AT (get e 1)) e fi)))

; Each two-level node and function record is named by its program's entry and its number: the
; static key of a memoized call reads a node by its name (mix-memo.qc's memo-name), not its contents.
(define NODES 0)
(define NODE-PREFIX nil)

(define (stamp t)
  (set! NODES (+ NODES 1))
  (put! t "id" (.. NODE-PREFIX NODES))
  t)

(define (at-from out e i fi)
  (while (<= i (len e))
    (push out (annot (get e i) fi))
    (set! i (+ i 1)))
  out)

(define (at-mixed e fi static-tag mixed-tag dyn-tag)
  (at-from (list (cond ((not (st? (get e 2))) dyn-tag) ((st? e) static-tag) (else mixed-tag))) e 2 fi))

(define (slot-flags fi slots key)
  (let ((out (table)) (i 1))
    (while (<= i (len slots))
      (push out (if (get (get fi key) (get slots i)) #t #f))
      (set! i (+ i 1)))
    out))

(define (at-let e fi)
  (let ((slot (get e 2)) (assigned (if (get (get fi "assigned") (get e 2)) #t #f)))
    (if (dyn? fi slot)
        (list "LETD" slot (annot (get e 3) fi) (annot (get e 4) fi) assigned (not assigned))
        (list (if (st? e) "LET" "LETS") slot (annot (get e 3) fi) (annot (get e 4) fi)))))

(define MEMO-TARGETS nil)

(define (at-call e fi)
  (let ((g (get FNS (get e 2))))
    (if (get MEMO e) (put! MEMO-TARGETS (get g "name") #t))
    (at-from (list (cond ((get MEMO e) "MEMO") ((st? e) "CALL") (else "UNF")) (get g "rec")) e 3 fi)))

(define (at-prim e fi)
  (let ((n (- (len e) 2)) (op (get e 2)))
    (at-from (list (cond ((not (st? e)) "PD") ((get N-ARY op) "PN") ((= n 1) "P1") ((= n 2) "P2") ((= n 3) "P3") (else "PN")) op)
             e 3 fi)))

(define AT (table))
(put! AT "const" (fn (e fi) (list "K" (get e 2))))
(put! AT "var" (fn (e fi) (list (if (dyn? fi (get e 2)) "DV" "V") (get e 2))))
(put! AT "glob" (fn (e fi) (list "G" (get e 2))))
(put! AT "ext" (fn (e fi) (list "GGET" (list "K" (get e 2)))))
(put! AT "if" (fn (e fi) (at-mixed e fi "IF" "IFS" "IFD")))
(put! AT "do" (fn (e fi) (at-from (list (if (st? e) "DO" "DOD")) e 2 fi)))
(put! AT "let" at-let)
(put! AT "set" (fn (e fi) (list (if (dyn? fi (get e 2)) "SETD" "SET") (get e 2) (annot (get e 3) fi))))
(put! AT "while" (fn (e fi) (at-mixed e fi "WHILE" "WHILES" "WHILED")))
(put! AT "call" at-call)
(put! AT "prim" at-prim)
(put! AT "fn" (fn (e fi) (list "FN" (get e 2) (slot-flags fi (get e 2) "assigned") (annot (get e 3) fi) (get e 4))))
(put! AT "letvc" (fn (e fi) (list "LETVC" (get e 2) (annot (get e 3) fi) (annot (get e 4) fi) (annot (get e 5) fi))))
(put! AT "forinc" (fn (e fi) (at-from (list "FORINC" (get e 2)) e 3 fi)))
(put! AT "fnc" (fn (e fi) (list "FNC" (get e 2) (annot (get e 3) fi) (get e 4) (annot (get e 5) fi))))
(put! AT "dcall" (fn (e fi) (at-from (list "DCALL") e 2 fi)))
(put! AT "and" (fn (e fi) (at-mixed e fi "AND" "ANDS" "ANDD")))
(put! AT "or" (fn (e fi) (at-mixed e fi "OR" "ORS" "ORD")))
(put! AT "cell" (fn (e fi) (list "CELL" (get e 2) (annot (get e 3) fi) (annot (get e 4) fi) (annot (get e 5) fi) (annot (get e 6) fi))))
(put! AT "steal" (fn (e fi) (list "STEAL" (get e 2) (get e 3) (annot (get e 4) fi) (annot (get e 5) fi) (annot (get e 6) fi))))
(put! AT "cget" (fn (e fi) (list "CGET" (get e 2))))
(put! AT "cset" (fn (e fi) (list "CSET" (get e 2) (annot (get e 3) fi))))
(put! AT "for" (fn (e fi) (at-from (list "FOR" (get e 2)) e 3 fi)))
(put! AT "at" (fn (e fi) (if (st? e) (annot (get e 3) fi) (list "ATL" (annot (get e 2) fi) (annot (get e 3) fi)))))
(put! AT "loop" (fn (e fi) (list "WHILED" (annot (get e 2) fi) (annot (get e 3) fi))))
(put! AT "forin" (fn (e fi) (at-from (list "FORIN" (get e 2)) e 3 fi)))
(put! AT "letv" (fn (e fi) (list "LETV" (get e 2) (annot (get e 3) fi) (annot (get e 4) fi))))
(put! AT "va" (fn (e fi) (list "VA" (get e 2) (annot (get e 3) fi))))
(put! AT "vaview" (fn (e fi) (at-from (list "VAVIEW" (get e 2) (get e 3)) e 4 fi)))
(put! AT "throw*" (fn (e fi) (at-from (list "THROWS" (get e 2)) e 3 fi)))
(put! AT "esc" (fn (e fi) (list "ESC" (get e 2) (get e 3) (annot (get e 4) fi))))
(put! AT "throw" (fn (e fi) (list "THROW" (get e 2) (annot (get e 3) fi))))
(put! AT "gget" (fn (e fi) (list "GGET" (annot (get e 2) fi))))
(put! AT "gset" (fn (e fi) (list "GSET" (annot (get e 2) fi) (annot (get e 3) fi))))

; The two-level function record of fi (mix-spec.qc's F- fields); its body is annotated later.
(define (fn-record fi)
  (let ((slots (table)) (i 1))
    (while (<= i (get fi "nparams"))
      (push slots i)
      (set! i (+ i 1)))
    (list (get fi "name") slots (slot-flags fi slots "bt") nil (slot-flags fi slots "assigned")
          (let ((subst (slot-flags fi slots "assigned")) (j 1))
            (while (<= j (len subst))
              (put! subst j (not (get subst j)))
              (set! j (+ j 1)))
            subst)
          (get fi "pure"))))

; ---- purity: a function whose body, and every function it calls, writes nothing ----

(define IMPURE (tag-set '("set" "cset" "gset" "dcall" "throw" "throw*" "forin" "forinc")))
(define IMPURE-PRIMS (tag-set '("put!" "method" "call*")))

(define (writes? e)
  (cond ((not (pair? e)) #f)
        ((get IMPURE (get e 1)) #t)
        ((and (= (get e 1) "prim") (get IMPURE-PRIMS (get e 2))) #t)
        ((and (= (get e 1) "call") (not (get (get FNS (get e 2)) "pure"))) #t)
        ((or (= (get e 1) "fn") (= (get e 1) "fnc") (= (get e 1) "const")) #f)
        (else (writes-from? e 2))))

(define (writes-from? e i)
  (let ((w #f))
    (while (and (not w) (<= i (len e)))
      (set! w (writes? (get e i)))
      (set! i (+ i 1)))
    w))

; Purity as a greatest fixpoint: every function starts pure; a write makes it impure.
(define (purity names)
  (each-fn names (fn (g) (put! g "pure" #t)))
  (set! CHANGED #t)
  (while CHANGED
    (set! CHANGED #f)
    (each-fn names (fn (g) (if (and (get g "pure") (writes? (get g "core")))
                               (do (put! g "pure" #f) (set! CHANGED #t)))))))

; ---- the analysis ----

(define (each-fn names f)
  (let ((i 1))
    (while (<= i (len names))
      (f (get FNS (get names i)))
      (set! i (+ i 1)))))

; The two-level program of `prog` for entry function `entry` with `division` (a list: #t for
; each dynamic parameter): (entry record, memoized records).
(define (bta prog entry division)
  (collect prog)
  (if (not (get FNS entry)) (bta-error (.. "no function " entry)))
  (set! NBT (table))
  (set! MEMO (table))
  (set! NFORCED (table))
  (set! MEMO-TARGETS (table))
  (let ((names (reachable entry)) (fi (get FNS entry)) (i 1))
    (purity names)
    (each-fn names (fn (g) (put! g "helper" (helper? g))))
    (while (<= i (len division))
      (raise fi i (get division i))
      (set! i (+ i 1)))
    (set! CHANGED #t)
    (while CHANGED
      (set! CHANGED #f)
      (each-fn names an-fn-body))
    (set! NODES 0)
    (set! NODE-PREFIX (.. entry "#"))
    (each-fn names (fn (g) (put! g "rec" (stamp (fn-record g)))))
    (each-fn names (fn (g) (put! (get g "rec") F-BODY (annot (get g "core") g))))
    (let ((memo (table)))
      (each-fn names (fn (g) (if (get MEMO-TARGETS (get g "name")) (push memo (get g "rec")))))
      (if (not (get MEMO-TARGETS entry)) (push memo (get fi "rec")))
      (list (get fi "rec") memo))))

; mix: the residual program of `prog` specialized to the static arguments `svals` of `entry`.
(define (mix prog entry division svals prefix)
  (specialize (bta prog entry division) svals prefix))
