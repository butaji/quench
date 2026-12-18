; qc-interp: an interpreter of QuenchCode, written in the L0 subset of mix (dsl/mix.qc) as quoted
; data, in the style of interp-prog. Mix specializes it to a subject program: P1 gives a target,
; P2 a compiler, P3 a cogen (dsl/tests/futamura.qc).
;
; A subject program is a list of definitions ((name (params) body) ...), its entry `main`, the
; same format as mix-prog's subjects. Its forms: numbers, true, false, symbols, (quote v),
; (if c t e), (let ((x r)) body), (do e ...), (fn (params) body) (a closure), calls of defined
; functions, closure calls (a local bound to a closure), primitives (any other head), and a
; defined function named as a value (a closure with no captured values).
;
; Environments are a static list of names and a dynamic list of values: a variable is a static
; position in the value list. A closure value is (fid captured-values); fid indexes the static
; table of entries (fid node names), one per def and per fn literal, built up front by ip-table.
; A closure call with a dynamic fid is The Trick: a walk over the static table, each step a test
; of fid against a static index, running that entry's body under static code (ip-trick).
;
; Mix generalizes static arithmetic passed to a recursive call under dynamic control, so every
; recursion here walks a static list by its tail (slice) and an index is the length of a static
; prefix: nothing static becomes dynamic because of a counter. Only kernel primitives and the
; interpreter's own functions are used: prelude helpers (cons, nil?, first, rest) are not pure
; to mix, so they would make static code dynamic.

(define qc-interp-prog '(
 (main (prog args) (ip-run prog args (ip-table prog)))
 (ip-run (prog args ft) (ip-call prog (ip-find (quote main) prog) args ft))
 (ip-find (name prog)
   (if (eq (len prog) 0) (quote ())
   (if (eq (item (item prog 0) 0) name) (item prog 0)
       (ip-find name (slice prog 1 (len prog))))))
 (ip-call (prog d argv ft) (ip-ev (item d 2) (item d 1) argv prog ft))

 ; ---- the static table: entries (fid node names), node a fn form, names the scope at node
 (ip-table (prog) (ip-enum (concat (ip-defs prog) (ip-bodies prog)) 0))
 (ip-enum (xs i)
   (if (eq (len xs) 0) (quote ())
       (concat (list (concat (list i) (item xs 0))) (ip-enum (slice xs 1 (len xs)) (+ i 1)))))
 (ip-defs (prog)
   (if (eq (len prog) 0) (quote ())
       (concat (list (list (list (quote fn) (item (item prog 0) 1) (item (item prog 0) 2)) (quote ())))
               (ip-defs (slice prog 1 (len prog))))))
 (ip-bodies (prog)
   (if (eq (len prog) 0) (quote ())
       (concat (ip-lits (item (item prog 0) 2) (item (item prog 0) 1))
               (ip-bodies (slice prog 1 (len prog))))))
 (ip-lits (e names)
   (if (list? e) (if (eq e (quote ())) (quote ()) (ip-lits-form e names)) (quote ())))
 (ip-lits-form (e names)
   (if (eq (item e 0) (quote quote)) (quote ())
   (if (eq (item e 0) (quote fn))
       (concat (list (list e names)) (ip-lits (item e 2) (concat (item e 1) names)))
   (if (eq (item e 0) (quote let))
       (concat (ip-lits (item (item (item e 1) 0) 1) names)
               (ip-lits (item e 2) (concat (list (item (item (item e 1) 0) 0)) names)))
       (ip-lits-all e names)))))
 (ip-lits-all (xs names)
   (if (eq (len xs) 0) (quote ())
       (concat (ip-lits (item xs 0) names) (ip-lits-all (slice xs 1 (len xs)) names))))
 (ip-fid (node names ft) (ip-fid-at node names ft))
; WORKAROUND mix limitation (4): table walked by static tails; a counter under dynamic control is generalized.
 (ip-fid-at (node names tbl)
   (if (eq (len tbl) 0) (fail! (quote no-literal))
   (if (eq (item (item tbl 0) 1) node)
       (if (eq (item (item tbl 0) 2) names) (item (item tbl 0) 0)
           (ip-fid-at node names (slice tbl 1 (len tbl))))
       (ip-fid-at node names (slice tbl 1 (len tbl))))))

 ; ---- evaluation: ip-ev e names vals prog ft
 (ip-ev (e names vals prog ft)
   (if (sym? e) (ip-var e names vals prog ft)
   (if (list? e) (if (eq e (quote ())) e (ip-form e names vals prog ft)) e)))
 (ip-var (x names vals prog ft)
   (if (eq x (quote true)) true
   (if (eq x (quote false)) false
   (if (ip-has x names) (item vals (ip-index x names))
       (ip-global-value x prog ft)))))
; WORKAROUND mix limitation (4): tail walk, not a counter (see ip-trick).
 (ip-has (x xs)
   (if (eq (len xs) 0) false
   (if (eq (item xs 0) x) true (ip-has x (slice xs 1 (len xs))))))
; WORKAROUND mix limitation (4): index as the length of a static prefix, not a counter.
 (ip-index (x names) (len (ip-prefix x names)))
 (ip-prefix (x xs)
   (if (eq (item xs 0) x) (quote ())
       (concat (list (item xs 0)) (ip-prefix x (slice xs 1 (len xs))))))
 (ip-global-value (x prog ft)
   (let ((d (ip-find x prog)))
     (if (eq d (quote ())) (fail! (quote unbound))
     (if (eq (len (item d 1)) 0) (fail! (quote constant-global))
         (list (ip-fid (list (quote fn) (item d 1) (item d 2)) (quote ()) ft) (quote ()))))))
 (ip-form (e names vals prog ft)
   (if (eq (item e 0) (quote quote)) (item e 1)
   (if (eq (item e 0) (quote if))
       (if (ip-ev (item e 1) names vals prog ft)
           (ip-ev (item e 2) names vals prog ft)
           (ip-ev (item e 3) names vals prog ft))
   (if (eq (item e 0) (quote let)) (ip-let e names vals prog ft)
   (if (eq (item e 0) (quote do)) (ip-seq (slice e 1 (len e)) names vals prog ft)
   (if (eq (item e 0) (quote fn)) (list (ip-fid e names ft) vals)
       (ip-app e names vals prog ft)))))))
; WORKAROUND mix limitation (1): concat/list in place of prelude cons, which mix cannot see as pure.
 (ip-let (e names vals prog ft)
   (let ((b (item (item e 1) 0)))
     (ip-ev (item e 2)
            (concat (list (item b 0)) names)
            (concat (list (ip-ev (item b 1) names vals prog ft)) vals)
            prog ft)))
 (ip-seq (forms names vals prog ft)
   (if (eq (len forms) 1) (ip-ev (item forms 0) names vals prog ft)
       (let ((u (ip-ev (item forms 0) names vals prog ft)))
         (ip-seq (slice forms 1 (len forms)) names vals prog ft))))
 (ip-app (e names vals prog ft)
   (let ((argv (ip-args (slice e 1 (len e)) names vals prog ft)))
     (ip-dispatch (item e 0) argv names vals prog ft)))
; WORKAROUND mix limitation (3) and (4): literal arguments skip the recursive ip-ev call, which mix would
; wrap in a one-call residual function; tail walk instead of a counter.
 (ip-args (xs names vals prog ft)
   (if (eq (len xs) 0) (quote ())
       (concat (list (if (if (sym? (item xs 0)) true (list? (item xs 0))) (ip-ev (item xs 0) names vals prog ft) (item xs 0)))
               (ip-args (slice xs 1 (len xs)) names vals prog ft))))
 (ip-dispatch (h argv names vals prog ft)
   (if (ip-has h names)
       (ip-apply (ip-var h names vals prog ft) argv prog ft)
       (ip-global h argv prog ft)))
; WORKAROUND mix limitation (2): apply-op with a non-literal op is never folded, so a prim call stays residual.
 (ip-global (h argv prog ft)
   (let ((d (ip-find h prog)))
     (if (eq d (quote ())) (apply-op h argv) (ip-call prog d argv ft))))

 ; ---- closure calls: The Trick over the static table
 (ip-apply (f argv prog ft) (ip-trick (item f 0) argv (item f 1) prog ft ft))
; WORKAROUND mix limitation (4): the table is walked by static tails; the test of fid is dynamic.
 (ip-trick (fid argv cap prog ft tbl)
   (if (eq (len tbl) 0) (fail! (quote bad-closure))
   (if (eq fid (item (item tbl 0) 0)) (ip-enter (item tbl 0) argv cap prog ft)
       (ip-trick fid argv cap prog ft (slice tbl 1 (len tbl))))))
 (ip-enter (ent argv cap prog ft)
   (ip-ev (item (item ent 1) 2)
          (concat (item (item ent 1) 1) (item ent 2))
          (concat argv cap) prog ft))
))
