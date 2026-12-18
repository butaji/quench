; The first Futamura law: running the residual equals running the program,
; (eval (pe-program p)) = (eval p). Inputs read from a cell are dynamic to the specializer.

(define pe-law (fn (name p) (check name (eval (pe-program p)) (eval p))))

; Static code folds away entirely.
(check 'fold-static (pe-program '(+ 1 (* 2 3))) '(do 7))
(check 'fold-let (pe-program '(let ((x 2) (y (+ x 1))) (* x y))) '(do 6))
(check 'fold-static-branch (pe-program '(if (< 1 2) 'yes 'no)) '(do (quote yes)))

; A closure applied to static arguments unfolds; a static list drives a static loop.
(pe-law 'map-law '(map (fn (x) (* x x)) '(1 2 3)))

; Dynamic inputs.
(define pe-in '(let ((c (alloc 1))) (store! c 0 7) c))
(pe-law 'dyn-arith (list 'let (list (list 'c pe-in)) '(+ (load c 0) (* 2 3))))
(pe-law 'dyn-branch (list 'let (list (list 'c pe-in)) '(if (< (load c 0) 5) 'small 'big)))
(pe-law 'dyn-closure (list 'let (list (list 'c pe-in)) '(let ((f (fn (x) (+ x (load c 0))))) (f (f 1)))))

; A type test on a dynamic value refines it: the inner test folds.
(define pe-refined (list 'let (list (list 'c pe-in))
  '(let ((x (load c 0))) (if (int? x) (if (int? x) 'int-twice 'never) 'other))))
(pe-law 'refine-law pe-refined)
(check 'refine-folds-inner-test (pe-mentions? (pe-program pe-refined) ''never) false)

; Recursion through self-application (the shape Lua loops lower to) becomes a residual
; function; the dynamic bound is generalized, the static step stays folded.
(define pe-loop (list 'let (list (list 'c pe-in))
  '((fn (lp) (lp lp 0 0)) (fn (lp i acc) (if (< i (load c 0)) (lp lp (+ i 1) (+ acc i)) acc)))))
(pe-law 'loop-law pe-loop)

(define pe-fact (list 'let (list (list 'c pe-in))
  '(let ((fact (fn (self n) (if (< n 2) 1 (* n (self self (- n 1))))))) (fact fact (load c 0)))))
(pe-law 'fact-law pe-fact)

; Globals defined by the program stay residual definitions.
(pe-law 'define-law (list 'let (list (list 'c pe-in))
  '(do (define pe-test-fib (fn (n) (if (< n 2) n (+ (pe-test-fib (- n 1)) (pe-test-fib (- n 2))))))
       (pe-test-fib (load c 0)))))

; Control stays residual and keeps its meaning.
(pe-law 'reset-shift (list 'let (list (list 'c pe-in)) '(reset (+ (load c 0) (shift k (k (k 10)))))))
(pe-law 'shift-escape (list 'let (list (list 'c pe-in)) '(+ 100 (reset (+ 1 (shift k (load c 0)))))))

; Prelude functions over dynamic data unfold until recursion, then residualize.
(pe-law 'fold-dynamic (list 'let (list (list 'c pe-in)) '(fold + 0 (list (load c 0) 2 3))))

; Partially static lists: argument/result lists and tagged records vanish when consumed.
(define pe-ps (list 'let (list (list 'c pe-in))
  '(let ((r (list 'rec (load c 0) 2))) (+ (item r 1) (item r 2)))))
(pe-law 'plist-law pe-ps)
(check 'plist-no-list (pe-mentions? (pe-program pe-ps) 'list) false)
(pe-law 'plist-results (list 'let (list (list 'c pe-in))
  '(let ((f (fn (args) (list (+ (item args 0) 1) (item args 1)))))
     (item (f (list (load c 0) 5)) 0))))
(pe-law 'plist-escape (list 'let (list (list 'c pe-in)) '(list 1 (load c 0))))

; A shift whose body runs a residual loop never uses its continuation: the loop must not carry
; the continuation as an argument, or the printer would refuse the residual shift.
(define pe-resumed-shift? (fn (t)
  (if (and (list? t) (not (nil? t)))
    (if (and (eq (first t) 'shift) (eq (len t) 3)) (or (pe-resumes? (item t 1) (item t 2)) (any? (fn (s) (pe-resumed-shift? s)) t))
      (any? (fn (s) (pe-resumed-shift? s)) t))
    false)))
(define pe-loop-escape (list 'let (list (list 'c pe-in))
  '(reset (+ 1 (shift k ((fn (lp) (lp lp 0)) (fn (lp i) (if (< i (load c 0)) (lp lp (+ i 1)) i))))))))
(pe-law 'loop-escape-law pe-loop-escape)
(check 'loop-escape-no-resumed-shift (pe-resumed-shift? (pe-program pe-loop-escape)) false)

; A cell of static size knows its length: cell-len of it folds in the residual.
(define pe-sized (list 'let (list (list 'c '(alloc 8)))
  '(do (store! c 7 3) (+ (cell-len c) (load c 7)))))
(pe-law 'sized-cell-law pe-sized)
(check 'sized-cell-len-folds (pe-mentions? (pe-program pe-sized) 'cell-len) false)

; Store-to-load forwarding: a slot just written is read back without a load, and a write to
; another slot leaves it so. A call may write any cell it can reach, so a load after one stays.
(define pe-fwd '(let ((c (alloc 2))) (store! c 0 5) (store! c 1 6) (+ (load c 0) (load c 1))))
(pe-law 'forward-law pe-fwd)
(check 'forward-folds (pe-mentions? (pe-program pe-fwd) 'load) false)
(define pe-call-alias '(let ((c (alloc 2)) (h (alloc 1)))
  (do (store! h 0 (fn (d) (store! d 0 9)))
      (store! c 0 5)
      ((load h 0) c)
      (load c 0))))
(pe-law 'call-alias-law pe-call-alias)
(check 'call-alias-keeps-load (pe-mentions? (pe-program pe-call-alias) 'load) true)
; A cell stored into another fresh cell is an alias through that cell: the write through the
; loaded name must reach the first cell's slot.
(define pe-content-alias '(let ((c (alloc 1)) (h (alloc 1)))
  (do (store! c 0 5) (store! h 0 c) (store! (load h 0) 0 9) (load c 0))))
(pe-law 'content-alias-law pe-content-alias)
; A residual load from a fresh cell may read back a cell stored into it: that cell escapes, so
; an unwritten slot of it is no longer known to be nil.
(define pe-read-back '(let ((c (alloc 2)) (h (alloc 1)))
  (do (store! c 0 5) (store! h 0 c)
      (out! "")
      (store! (load h 0) 1 9)
      (load c 1))))
(pe-law 'read-back-law pe-read-back)
(check 'read-back-keeps-load (pe-mentions? (pe-program pe-read-back) 'load) true)
; A residual call may write any cell passed to it: the cell is no longer fresh. (The callee is
; made before c is bound, so that c is not captured by its environment.)
(define pe-call-alias-slot1 '(let ((h (alloc 1)))
  (do (store! h 0 (fn (d) (store! d 1 9)))
      (let ((c (alloc 2)))
        (do (store! c 0 5) ((load h 0) c) (load c 1))))))
(pe-law 'call-alias-slot1-law pe-call-alias-slot1)

; A tag test on a dynamic value is emitted once per block: a second test of the same value reuses
; the first. In the then-arm of a test bound to a variable (the `or` lowering), the subject has
; the tested type, so its own test folds.
(define pe-count (fn (t x)
  (if (eq t x) 1 (if (and (list? t) (not (nil? t))) (fold (fn (acc s) (+ acc (pe-count s x))) 0 t) 0))))
; The inputs of a closure that escapes into memory are dynamic parameters.
(define pe-twice '(let ((h (alloc 1)))
  (do (store! h 0 (fn (x) (let ((a (int? x)) (b (int? x))) (list a b)))) (load h 0))))
(check 'tag-test-emitted-once (pe-count (pe-program pe-twice) 'int?) 1)
(define pe-or-refined '(let ((h (alloc 1)))
  (do (store! h 0 (fn (x) (let ((o (int? x))) (if o (int? x) 'other)))) (load h 0))))
(check 'tag-refine-folds-then (pe-count (pe-program pe-or-refined) 'int?) 1)
(pe-law 'tag-refine-law '(let ((h (alloc 1)))
  (do (store! h 0 (fn (x) (let ((o (int? x))) (if o (int? x) 'other)))) ((load h 0) 5))))
(check 'tag-or-twice (pe-count (pe-program '(let ((h (alloc 1)))
  (do (store! h 0 (fn (x) (let ((a (or (int? x) (f64? x))) (b (or (int? x) 0))) (list a b)))) (load h 0)))) 'int?) 1)

; Variadic functions: a call's arguments are packed into one list, which specializes like any
; value. Static arguments fold; dynamic ones stay residual; an escaping one is a residual fn
; whose parameter receives the list.
(check 'variadic-static-folds (pe-program '(let ((v (fn args (len args)))) (v 1 2 3))) '(do 3))
(check 'variadic-zero-folds (pe-program '(let ((v (fn args (len args)))) (v))) '(do 0))
(pe-law 'variadic-items-law '(let ((v (fn args (list (item args 1) (len args))))) (v 4 5 6)))
(pe-law 'variadic-dyn-law (list 'let (list (list 'c pe-in)) '(let ((v (fn args (list (len args) (load c 0) (item args 1))))) (v 1 (load c 0) 3))))
(check 'variadic-len-folds (pe-mentions? (pe-program (list 'let (list (list 'c pe-in)) '(let ((v (fn args (len args)))) (v 1 (load c 0))))) 'len) false)
(pe-law 'variadic-zero-dyn-law (list 'let (list (list 'c pe-in)) '(let ((v (fn args (+ (len args) (load c 0))))) (+ (v) (v 4 4)))))
(pe-law 'variadic-escape-law (list 'let (list (list 'c pe-in)) '(let ((cell (alloc 1))) (do (store! cell 0 (fn args (+ (len args) (load c 0)))) ((load cell 0) 1 2)))))
(pe-law 'variadic-loop-law (list 'let (list (list 'c pe-in)) '(let ((mk (fn (self) (fn args (if (< (item args 0) (load c 0)) ((self self) (+ (item args 0) 1) (len args)) args))))) ((mk mk) 0 9))))

; fn-arity: the parameter count, or -1 for a variadic function. The PE folds it when the closure
; is static, and a dynamic closure's arity is folded too.
(check 'fn-arity-static (pe-program '(let ((v (fn args 0)) (w (fn (a b) 0))) (list (fn-arity v) (fn-arity w) (fn-arity (fn (x) x)) (fn-arity +))))
  '(do (quote (-1 2 1 2))))
(check 'fn-arity-dyn-folds (pe-mentions? (pe-program (list 'let (list (list 'c pe-in)) '(let ((w (fn args (load c 0)))) (list (fn-arity w) (load c 0))))) 'fn-arity) false)
(pe-law 'fn-arity-dyn-law (list 'let (list (list 'c pe-in)) '(let ((w (fn args (load c 0)))) (list (fn-arity w) (load c 0)))))
(pe-law 'fn-arity-escape-law (list 'let (list (list 'c pe-in)) '(let ((cell (alloc 1)) (w (fn (a b) (load c 0)))) (do (store! cell 0 w) (fn-arity (load cell 0))))))

; A closure that captured a parameter, held by a global, is applied the same way on every path:
; its environment is a frame, and the partial evaluator reads it as the frame it is.
(pe-law 'captured-global '(do (define g ((fn (k) (fn (x) (+ x k))) 1)) (g 5)))
(check 'captured-global-value (eval (pe-program '(do (define g ((fn (k) (fn (x) (+ x k))) 1)) (g 5)))) 6)
(check 'closure-list-value (eval '(do (define a (map (fn (k) (fn (x) (+ x k))) '(1 2 3))) (map (fn (f) (f 1)) a))) '(2 3 4))
