; The interpreter law: for each program p, (interp p ()) equals (eval p).
; Programs avoid the prelude names and kernel primitive names they define, since eval
; defines its globals in the host, and avoid closure results (closures differ by tag).

; Arithmetic and primitives
(check 'arith-add-mul (interp '(+ 1 (* 2 3)) ()) (eval '(+ 1 (* 2 3))))
(check 'arith-sub-div (interp '(- 10 (/ 9 3)) ()) (eval '(- 10 (/ 9 3))))
(check 'arith-bits (interp '(bor (shl 1 4) (rem 17 5)) ()) (eval '(bor (shl 1 4) (rem 17 5))))
(check 'arith-float (interp '(/ 1.0 4) ()) (eval '(/ 1.0 4)))
(check 'compare-if (interp '(if (< 1 2) 10 20) ()) (eval '(if (< 1 2) 10 20)))
(check 'if-no-else (interp '(if (eq 1 2) 1) ()) (eval '(if (eq 1 2) 1)))
(check 'if-zero-true (interp '(if 0 'yes 'no) ()) (eval '(if 0 'yes 'no)))
(check 'empty-do (interp '(do) ()) (eval '(do)))
(check 'empty-let (interp '(let () 5) ()) (eval '(let () 5)))

; Quote and lists
(check 'quote-list (interp '(quote (a (b 1) c)) ()) (eval '(quote (a (b 1) c))))
(check 'list-build (interp '(list 1 2 (quote x)) ()) (eval '(list 1 2 (quote x))))
(check 'list-len (interp '(len (concat '(1 2) (list 3 4))) ()) (eval '(len (concat '(1 2) (list 3 4)))))
(check 'list-item (interp '(item '(1 2 3) 2) ()) (eval '(item '(1 2 3) 2)))
(check 'let-quote-cons (interp '(let ((xs '(1 2))) (cons 0 xs)) ()) (eval '(let ((xs '(1 2))) (cons 0 xs))))

; Let, lambdas and closures
(check 'let-sequential (interp '(let ((x 2) (y (+ x 1))) (* x y)) ()) (eval '(let ((x 2) (y (+ x 1))) (* x y))))
(check 'let-shadow (interp '(let ((x 1)) (let ((x (+ x 10))) x)) ()) (eval '(let ((x 1)) (let ((x (+ x 10))) x))))
(check 'lambda-app (interp '((fn (x y) (- x y)) 10 4) ()) (eval '((fn (x y) (- x y)) 10 4)))
(check 'lambda-zero-args (interp '((fn () 42)) ()) (eval '((fn () 42))))
(check 'let-closure (interp '(let ((f (fn (x) (* x x)))) (f 7)) ()) (eval '(let ((f (fn (x) (* x x)))) (f 7))))
(check 'closure-capture (interp '(let ((mk (fn (n) (fn (x) (+ x n))))) (let ((add5 (mk 5))) (add5 10))) ())
  (eval '(let ((mk (fn (n) (fn (x) (+ x n))))) (let ((add5 (mk 5))) (add5 10)))))
(check 'higher-order (interp '(let ((twice (fn (f x) (f (f x))))) (twice (fn (y) (* y 3)) 2)) ())
  (eval '(let ((twice (fn (f x) (f (f x))))) (twice (fn (y) (* y 3)) 2))))
(check 'prim-as-value (interp '(let ((g +)) (g 2 3)) ()) (eval '(let ((g +)) (g 2 3))))
(check 'fold-prim (interp '(fold + 0 '(1 2 3 4)) ()) (eval '(fold + 0 '(1 2 3 4))))

; Globals and recursion
(check 'define-simple (interp '(do (define sq (fn (x) (* x x))) (sq 9)) ()) (eval '(do (define sq (fn (x) (* x x))) (sq 9))))
(check 'define-redefine (interp '(do (define g 3) (define g (* g 2)) g) ()) (eval '(do (define g 3) (define g (* g 2)) g)))
(check 'define-multi-form (interp '(do (define h (fn (x) (define tmp (* x 2)) (+ tmp 1))) (h 5)) ())
  (eval '(do (define h (fn (x) (define tmp (* x 2)) (+ tmp 1))) (h 5))))
(check 'fib (interp '(do (define fib (fn (n) (if (< n 2) n (+ (fib (- n 1)) (fib (- n 2)))))) (fib 12)) ())
  (eval '(do (define fib (fn (n) (if (< n 2) n (+ (fib (- n 1)) (fib (- n 2)))))) (fib 12))))
(check 'factorial (interp '(do (define factorial (fn (n) (if (< n 1) 1 (* n (factorial (- n 1)))))) (factorial 10)) ())
  (eval '(do (define factorial (fn (n) (if (< n 1) 1 (* n (factorial (- n 1)))))) (factorial 10))))
(check 'ackermann (interp '(do (define ack (fn (m n) (if (eq m 0) (+ n 1) (if (eq n 0) (ack (- m 1) 1) (ack (- m 1) (ack m (- n 1))))))) (ack 2 3)) ())
  (eval '(do (define ack (fn (m n) (if (eq m 0) (+ n 1) (if (eq n 0) (ack (- m 1) 1) (ack (- m 1) (ack m (- n 1))))))) (ack 2 3))))
(check 'sum-to-tail (interp '(do (define sum-to (fn (n acc) (if (< n 1) acc (sum-to (- n 1) (+ acc n))))) (sum-to 100 0)) ())
  (eval '(do (define sum-to (fn (n acc) (if (< n 1) acc (sum-to (- n 1) (+ acc n))))) (sum-to 100 0))))
(check 'mutual-recursion (interp '(do (define ev-p (fn (n) (if (eq n 0) true (od-p (- n 1))))) (define od-p (fn (n) (if (eq n 0) false (ev-p (- n 1))))) (ev-p 10)) ())
  (eval '(do (define ev-p (fn (n) (if (eq n 0) true (od-p (- n 1))))) (define od-p (fn (n) (if (eq n 0) false (ev-p (- n 1))))) (ev-p 10))))

; Recursion over lists with interpreted helpers
(check 'list-sum (interp '(do (define isum (fn (xs) (if (eq xs ()) 0 (+ (item xs 0) (isum (rest xs)))))) (isum '(1 2 3 4))) ())
  (eval '(do (define isum (fn (xs) (if (eq xs ()) 0 (+ (item xs 0) (isum (rest xs)))))) (isum '(1 2 3 4)))))
(check 'list-map (interp '(do (define imap (fn (f xs) (if (eq xs ()) () (cons (f (first xs)) (imap f (rest xs)))))) (imap (fn (x) (* x 10)) '(1 2 3))) ())
  (eval '(do (define imap (fn (f xs) (if (eq xs ()) () (cons (f (first xs)) (imap f (rest xs)))))) (imap (fn (x) (* x 10)) '(1 2 3)))))

; Byte strings
(check 'bytes-concat (interp '(bytes-concat "ab" "cd") ()) (eval '(bytes-concat "ab" "cd")))
(check 'bytes-len-at (interp '(+ (bytes-len "héllo") (byte-at "AB" 1)) ()) (eval '(+ (bytes-len "héllo") (byte-at "AB" 1))))
(check 'bytes-num (interp '(bytes-concat "n=" (num->bytes (+ 40 2))) ()) (eval '(bytes-concat "n=" (num->bytes (+ 40 2)))))

; Delimited continuations
(check 'reset-shift-twice (interp '(reset (+ 1 (shift k (k (k 10))))) ()) (eval '(reset (+ 1 (shift k (k (k 10)))))))
(check 'reset-abort (interp '(+ 100 (reset (+ 1 (shift k 5)))) ()) (eval '(+ 100 (reset (+ 1 (shift k 5))))))
(check 'reset-unused-k (interp '(reset (shift k 7)) ()) (eval '(reset (shift k 7))))
(check 'reset-normal (interp '(reset 5) ()) (eval '(reset 5)))
(check 'reset-scale (interp '(reset (* 2 (shift k (k 3)))) ()) (eval '(reset (* 2 (shift k (k 3))))))
(check 'reset-do (interp '(reset (do (shift k (k 1)) (+ 40 2))) ()) (eval '(reset (do (shift k (k 1)) (+ 40 2)))))
(check 'reset-let (interp '(reset (let ((a (shift k (k 10)))) (+ a 1))) ()) (eval '(reset (let ((a (shift k (k 10)))) (+ a 1)))))
(check 'reset-nested (interp '(reset (+ 1 (reset (+ 10 (shift k (k 100)))))) ()) (eval '(reset (+ 1 (reset (+ 10 (shift k (k 100))))))))
(check 'reset-nested-outer (interp '(reset (+ 1 (reset (+ 10 (shift k (shift j (j (k 5)))))))) ())
  (eval '(reset (+ 1 (reset (+ 10 (shift k (shift j (j (k 5))))))))))
(check 'shift-in-function (interp '(do (define emit (fn (x) (shift k (list x (k 0))))) (reset (+ 5 (emit 1)))) ())
  (eval '(do (define emit (fn (x) (shift k (list x (k 0))))) (reset (+ 5 (emit 1))))))
(check 'reset-in-function (interp '(do (define h (fn (x) (reset (+ x (shift k (k x)))))) (h 4)) ())
  (eval '(do (define h (fn (x) (reset (+ x (shift k (k x)))))) (h 4))))

; Variadic functions: a single parameter takes the list of all the arguments.
(check 'variadic-zero (interp '((fn args (len args))) ()) (eval '((fn args (len args)))))
(check 'variadic-one (interp '((fn args (item args 0)) 7) ()) (eval '((fn args (item args 0)) 7)))
(check 'variadic-three (interp '((fn args (list (len args) (item args 2))) 1 2 3) ()) (eval '((fn args (list (len args) (item args 2))) 1 2 3)))
(check 'variadic-bound (interp '(let ((f (fn args args))) (f 1 2 3)) ()) (eval '(let ((f (fn args args))) (f 1 2 3))))
(check 'variadic-capture (interp '(let ((mk (fn (n) (fn args (cons n args))))) ((mk 5) 6 7)) ())
  (eval '(let ((mk (fn (n) (fn args (cons n args))))) ((mk 5) 6 7))))

; The first projection of the interpreter: the residual of (interp 'p ()) with p static runs to
; the value the interpreter gives. Three shapes: arithmetic, a recursive loop with a global, and a
; closure over its environment. (The 2nd and 3rd projections are not here: see the PE's notes.)
(define p1-law (fn (name p) (check name (eval (pe-program (list 'interp (list 'quote p) ()))) (interp p ()))))
(p1-law 'proj1-arith '(+ 1 (* 2 3)))
(p1-law 'proj1-loop '(do (define p1-sum-to (fn (n acc) (if (< n 1) acc (p1-sum-to (- n 1) (+ acc n))))) (p1-sum-to 10 0)))
(p1-law 'proj1-closure '(let ((mk (fn (n) (fn (x) (+ x n))))) (let ((add5 (mk 5))) (add5 10))))

; A host closure applied by the interpreter keeps its captured environment (eval/env.rs frames).
(define host-add5 ((fn (n) (fn (x) (+ x n))) 5))
(check 'host-closure-env (interp '(host-add5 10) ()) 15)
(check 'env-pairs (env-pairs (item ((fn (a b) (fn (c) c)) 1 2) 3)) '((b 2) (a 1)))
