; interp-core.qc: what QuenchCode's and Lua's interpreters share, in mix's subject language. Both
; languages run on one VM, so their operations are the same primitives: a local is a cell (a
; residual variable once specialized), a global a VM global, a function a closure whose
; parameters are cells, a call a call, arithmetic and indexing the VM's own.
;
; Each language provides the three hooks the core calls: (ic-ev e env), its expression,
; (ic-body body env), a function's body run in its environment (Lua's catches return there), and
; (ic-mut? name env), whether anything may assign the local `name` (a static fact).
;
; An environment is a static list (name cell rest), nil when empty. Functions take up to nine
; parameters, calls up to nine arguments.

(define STRUCTURAL '("ic-lookup" "ic-vals" "ic-vals*"))

(define (ic-lookup env name)
  (cond ((not env) nil)
        ((= (get env 1) name) (get env 2))
        (else (ic-lookup (get env 3) name))))

(define (ic-var x env)
  (let ((c (ic-lookup env x)))
    (if c (cell-get c) (global-get x))))

(define (ic-set x v env)
  (let ((c (ic-lookup env x)))
    (if c (cell-set! c v) (global-set! x v))))

; The closure of a function with parameters ps[i..] and body `body`: each parameter a cell, the
; environment extended in order. One clause per arity: the arity is static, so each is a
; residual fn of that many parameters.
(define (ic-fn ps i body env)
  (let ((n (- (len ps) (- i 1))))
    (cond ((= n 0) (fn () (ic-body body env)))
          ((= n 1)
           (fn (p1)
             (let ((c1 (cell p1 (get ps i) (ic-mut? (get ps i) env))))
               (ic-body body (list (get ps i) c1 env)))))
          ((= n 2)
           (fn (p1 p2)
             (let ((c1 (cell p1 (get ps i) (ic-mut? (get ps i) env))) (c2 (cell p2 (get ps (+ i 1)) (ic-mut? (get ps (+ i 1)) env))))
               (ic-body body (list (get ps (+ i 1)) c2 (list (get ps i) c1 env))))))
          ((= n 3)
           (fn (p1 p2 p3)
             (let ((c1 (cell p1 (get ps i) (ic-mut? (get ps i) env))) (c2 (cell p2 (get ps (+ i 1)) (ic-mut? (get ps (+ i 1)) env))) (c3 (cell p3 (get ps (+ i 2)) (ic-mut? (get ps (+ i 2)) env))))
               (ic-body body (list (get ps (+ i 2)) c3 (list (get ps (+ i 1)) c2 (list (get ps i) c1 env)))))))
          ((= n 4)
           (fn (p1 p2 p3 p4)
             (let ((c1 (cell p1 (get ps i) (ic-mut? (get ps i) env))) (c2 (cell p2 (get ps (+ i 1)) (ic-mut? (get ps (+ i 1)) env))) (c3 (cell p3 (get ps (+ i 2)) (ic-mut? (get ps (+ i 2)) env))) (c4 (cell p4 (get ps (+ i 3)) (ic-mut? (get ps (+ i 3)) env))))
               (ic-body body (list (get ps (+ i 3)) c4 (list (get ps (+ i 2)) c3 (list (get ps (+ i 1)) c2 (list (get ps i) c1 env))))))))
          ((= n 5)
           (fn (p1 p2 p3 p4 p5)
             (let ((c1 (cell p1 (get ps i) (ic-mut? (get ps i) env))) (c2 (cell p2 (get ps (+ i 1)) (ic-mut? (get ps (+ i 1)) env))) (c3 (cell p3 (get ps (+ i 2)) (ic-mut? (get ps (+ i 2)) env))) (c4 (cell p4 (get ps (+ i 3)) (ic-mut? (get ps (+ i 3)) env))) (c5 (cell p5 (get ps (+ i 4)) (ic-mut? (get ps (+ i 4)) env))))
               (ic-body body (list (get ps (+ i 4)) c5 (list (get ps (+ i 3)) c4 (list (get ps (+ i 2)) c3 (list (get ps (+ i 1)) c2 (list (get ps i) c1 env)))))))))
          ((= n 6)
           (fn (p1 p2 p3 p4 p5 p6)
             (let ((c1 (cell p1 (get ps i) (ic-mut? (get ps i) env))) (c2 (cell p2 (get ps (+ i 1)) (ic-mut? (get ps (+ i 1)) env))) (c3 (cell p3 (get ps (+ i 2)) (ic-mut? (get ps (+ i 2)) env))) (c4 (cell p4 (get ps (+ i 3)) (ic-mut? (get ps (+ i 3)) env))) (c5 (cell p5 (get ps (+ i 4)) (ic-mut? (get ps (+ i 4)) env))) (c6 (cell p6 (get ps (+ i 5)) (ic-mut? (get ps (+ i 5)) env))))
               (ic-body body (list (get ps (+ i 5)) c6 (list (get ps (+ i 4)) c5 (list (get ps (+ i 3)) c4 (list (get ps (+ i 2)) c3 (list (get ps (+ i 1)) c2 (list (get ps i) c1 env))))))))))
          ((= n 7)
           (fn (p1 p2 p3 p4 p5 p6 p7)
             (let ((c1 (cell p1 (get ps i) (ic-mut? (get ps i) env))) (c2 (cell p2 (get ps (+ i 1)) (ic-mut? (get ps (+ i 1)) env))) (c3 (cell p3 (get ps (+ i 2)) (ic-mut? (get ps (+ i 2)) env))) (c4 (cell p4 (get ps (+ i 3)) (ic-mut? (get ps (+ i 3)) env))) (c5 (cell p5 (get ps (+ i 4)) (ic-mut? (get ps (+ i 4)) env))) (c6 (cell p6 (get ps (+ i 5)) (ic-mut? (get ps (+ i 5)) env))) (c7 (cell p7 (get ps (+ i 6)) (ic-mut? (get ps (+ i 6)) env))))
               (ic-body body (list (get ps (+ i 6)) c7 (list (get ps (+ i 5)) c6 (list (get ps (+ i 4)) c5 (list (get ps (+ i 3)) c4 (list (get ps (+ i 2)) c3 (list (get ps (+ i 1)) c2 (list (get ps i) c1 env)))))))))))
          ((= n 8)
           (fn (p1 p2 p3 p4 p5 p6 p7 p8)
             (let ((c1 (cell p1 (get ps i) (ic-mut? (get ps i) env))) (c2 (cell p2 (get ps (+ i 1)) (ic-mut? (get ps (+ i 1)) env))) (c3 (cell p3 (get ps (+ i 2)) (ic-mut? (get ps (+ i 2)) env))) (c4 (cell p4 (get ps (+ i 3)) (ic-mut? (get ps (+ i 3)) env))) (c5 (cell p5 (get ps (+ i 4)) (ic-mut? (get ps (+ i 4)) env))) (c6 (cell p6 (get ps (+ i 5)) (ic-mut? (get ps (+ i 5)) env))) (c7 (cell p7 (get ps (+ i 6)) (ic-mut? (get ps (+ i 6)) env))) (c8 (cell p8 (get ps (+ i 7)) (ic-mut? (get ps (+ i 7)) env))))
               (ic-body body (list (get ps (+ i 7)) c8 (list (get ps (+ i 6)) c7 (list (get ps (+ i 5)) c6 (list (get ps (+ i 4)) c5 (list (get ps (+ i 3)) c4 (list (get ps (+ i 2)) c3 (list (get ps (+ i 1)) c2 (list (get ps i) c1 env))))))))))))
          ((= n 9)
           (fn (p1 p2 p3 p4 p5 p6 p7 p8 p9)
             (let ((c1 (cell p1 (get ps i) (ic-mut? (get ps i) env))) (c2 (cell p2 (get ps (+ i 1)) (ic-mut? (get ps (+ i 1)) env))) (c3 (cell p3 (get ps (+ i 2)) (ic-mut? (get ps (+ i 2)) env))) (c4 (cell p4 (get ps (+ i 3)) (ic-mut? (get ps (+ i 3)) env))) (c5 (cell p5 (get ps (+ i 4)) (ic-mut? (get ps (+ i 4)) env))) (c6 (cell p6 (get ps (+ i 5)) (ic-mut? (get ps (+ i 5)) env))) (c7 (cell p7 (get ps (+ i 6)) (ic-mut? (get ps (+ i 6)) env))) (c8 (cell p8 (get ps (+ i 7)) (ic-mut? (get ps (+ i 7)) env))) (c9 (cell p9 (get ps (+ i 8)) (ic-mut? (get ps (+ i 8)) env))))
               (ic-body body (list (get ps (+ i 8)) c9 (list (get ps (+ i 7)) c8 (list (get ps (+ i 6)) c7 (list (get ps (+ i 5)) c6 (list (get ps (+ i 4)) c5 (list (get ps (+ i 3)) c4 (list (get ps (+ i 2)) c3 (list (get ps (+ i 1)) c2 (list (get ps i) c1 env)))))))))))))
          (else (fail "interp: a function of more than nine parameters")))))

; Argument i of a call whose arguments are es[first..].
(define (ic-arg es first i env) (ic-ev (get es (+ first (- i 1))) env))

; The values of the arguments es[i..], one each, in order: a chain mix folds into the direct call
; of them (mix-prelude.qc).
(define (ic-vals es i env)
  (if (> i (len es))
      ((global-get "vals%none"))
      (call* vals%cons (ic-ev (get es i) env) (ic-vals es (+ i 1) env))))

(define (ic-call f es first env) (call* f (ic-vals es first env)))

(define (ic-prim1 op a)
  (cond ((= op "not") (not a))
        ((= op "-") (- a))
        ((= op "len") (len a))
        (else (~ a))))

(define (ic-prim2 op a b)
  (cond ((= op "+") (+ a b)) ((= op "-") (- a b)) ((= op "*") (* a b)) ((= op "/") (/ a b))
        ((= op "//") (// a b)) ((= op "%") (% a b)) ((= op "^") (^ a b)) ((= op "&") (& a b))
        ((= op "|") (| a b)) ((= op "~") (~ a b)) ((= op "<<") (<< a b)) ((= op ">>") (>> a b))
        ((= op "=") (= a b)) ((= op "<") (< a b)) ((= op "<=") (<= a b)) ((= op ">") (> a b))
        ((= op ">=") (>= a b)) ((= op "get") (get a b))
        (else (.. a b))))

; A method call o:name(args) with arguments es[first..]: o evaluated once, then the arguments.
(define (ic-method o name es first env) (call* send%of o name (ic-vals es first env)))

; The fixed parameters of ps[i..]: a trailing "..." (QuenchCode's vararg mark) is none.
(define (ic-arity ps i)
  (let ((n (- (len ps) (- i 1))))
    (if (and (> n 0) (= (get ps (len ps)) "...")) (- n 1) n)))

; A vararg function: as ic-fn, and its varargs bound to "..." in the environment, one value that
; specialization makes the function's own (...).
(define (ic-fn-va ps i body env)
  (let ((n (ic-arity ps i)))
    (cond ((= n 0) (fn (...) (let ((va (call* va-pack (...)))) (ic-body body (list "..." va env)))))
          ((= n 1)
           (fn (p1 ...)
             (let ((va (call* va-pack (...))) (c1 (cell p1 (get ps i) (ic-mut? (get ps i) env))))
               (ic-body body (list "..." va (list (get ps i) c1 env))))))
          ((= n 2)
           (fn (p1 p2 ...)
             (let ((va (call* va-pack (...))) (c1 (cell p1 (get ps i) (ic-mut? (get ps i) env))) (c2 (cell p2 (get ps (+ i 1)) (ic-mut? (get ps (+ i 1)) env))))
               (ic-body body (list "..." va (list (get ps (+ i 1)) c2 (list (get ps i) c1 env)))))))
          ((= n 3)
           (fn (p1 p2 p3 ...)
             (let ((va (call* va-pack (...))) (c1 (cell p1 (get ps i) (ic-mut? (get ps i) env))) (c2 (cell p2 (get ps (+ i 1)) (ic-mut? (get ps (+ i 1)) env))) (c3 (cell p3 (get ps (+ i 2)) (ic-mut? (get ps (+ i 2)) env))))
               (ic-body body (list "..." va (list (get ps (+ i 2)) c3 (list (get ps (+ i 1)) c2 (list (get ps i) c1 env))))))))
          ((= n 4)
           (fn (p1 p2 p3 p4 ...)
             (let ((va (call* va-pack (...))) (c1 (cell p1 (get ps i) (ic-mut? (get ps i) env))) (c2 (cell p2 (get ps (+ i 1)) (ic-mut? (get ps (+ i 1)) env))) (c3 (cell p3 (get ps (+ i 2)) (ic-mut? (get ps (+ i 2)) env))) (c4 (cell p4 (get ps (+ i 3)) (ic-mut? (get ps (+ i 3)) env))))
               (ic-body body (list "..." va (list (get ps (+ i 3)) c4 (list (get ps (+ i 2)) c3 (list (get ps (+ i 1)) c2 (list (get ps i) c1 env)))))))))
          ((= n 5)
           (fn (p1 p2 p3 p4 p5 ...)
             (let ((va (call* va-pack (...))) (c1 (cell p1 (get ps i) (ic-mut? (get ps i) env))) (c2 (cell p2 (get ps (+ i 1)) (ic-mut? (get ps (+ i 1)) env))) (c3 (cell p3 (get ps (+ i 2)) (ic-mut? (get ps (+ i 2)) env))) (c4 (cell p4 (get ps (+ i 3)) (ic-mut? (get ps (+ i 3)) env))) (c5 (cell p5 (get ps (+ i 4)) (ic-mut? (get ps (+ i 4)) env))))
               (ic-body body (list "..." va (list (get ps (+ i 4)) c5 (list (get ps (+ i 3)) c4 (list (get ps (+ i 2)) c3 (list (get ps (+ i 1)) c2 (list (get ps i) c1 env))))))))))
          ((= n 6)
           (fn (p1 p2 p3 p4 p5 p6 ...)
             (let ((va (call* va-pack (...))) (c1 (cell p1 (get ps i) (ic-mut? (get ps i) env))) (c2 (cell p2 (get ps (+ i 1)) (ic-mut? (get ps (+ i 1)) env))) (c3 (cell p3 (get ps (+ i 2)) (ic-mut? (get ps (+ i 2)) env))) (c4 (cell p4 (get ps (+ i 3)) (ic-mut? (get ps (+ i 3)) env))) (c5 (cell p5 (get ps (+ i 4)) (ic-mut? (get ps (+ i 4)) env))) (c6 (cell p6 (get ps (+ i 5)) (ic-mut? (get ps (+ i 5)) env))))
               (ic-body body (list "..." va (list (get ps (+ i 5)) c6 (list (get ps (+ i 4)) c5 (list (get ps (+ i 3)) c4 (list (get ps (+ i 2)) c3 (list (get ps (+ i 1)) c2 (list (get ps i) c1 env)))))))))))
          ((= n 7)
           (fn (p1 p2 p3 p4 p5 p6 p7 ...)
             (let ((va (call* va-pack (...))) (c1 (cell p1 (get ps i) (ic-mut? (get ps i) env))) (c2 (cell p2 (get ps (+ i 1)) (ic-mut? (get ps (+ i 1)) env))) (c3 (cell p3 (get ps (+ i 2)) (ic-mut? (get ps (+ i 2)) env))) (c4 (cell p4 (get ps (+ i 3)) (ic-mut? (get ps (+ i 3)) env))) (c5 (cell p5 (get ps (+ i 4)) (ic-mut? (get ps (+ i 4)) env))) (c6 (cell p6 (get ps (+ i 5)) (ic-mut? (get ps (+ i 5)) env))) (c7 (cell p7 (get ps (+ i 6)) (ic-mut? (get ps (+ i 6)) env))))
               (ic-body body (list "..." va (list (get ps (+ i 6)) c7 (list (get ps (+ i 5)) c6 (list (get ps (+ i 4)) c5 (list (get ps (+ i 3)) c4 (list (get ps (+ i 2)) c3 (list (get ps (+ i 1)) c2 (list (get ps i) c1 env))))))))))))
          ((= n 8)
           (fn (p1 p2 p3 p4 p5 p6 p7 p8 ...)
             (let ((va (call* va-pack (...))) (c1 (cell p1 (get ps i) (ic-mut? (get ps i) env))) (c2 (cell p2 (get ps (+ i 1)) (ic-mut? (get ps (+ i 1)) env))) (c3 (cell p3 (get ps (+ i 2)) (ic-mut? (get ps (+ i 2)) env))) (c4 (cell p4 (get ps (+ i 3)) (ic-mut? (get ps (+ i 3)) env))) (c5 (cell p5 (get ps (+ i 4)) (ic-mut? (get ps (+ i 4)) env))) (c6 (cell p6 (get ps (+ i 5)) (ic-mut? (get ps (+ i 5)) env))) (c7 (cell p7 (get ps (+ i 6)) (ic-mut? (get ps (+ i 6)) env))) (c8 (cell p8 (get ps (+ i 7)) (ic-mut? (get ps (+ i 7)) env))))
               (ic-body body (list "..." va (list (get ps (+ i 7)) c8 (list (get ps (+ i 6)) c7 (list (get ps (+ i 5)) c6 (list (get ps (+ i 4)) c5 (list (get ps (+ i 3)) c4 (list (get ps (+ i 2)) c3 (list (get ps (+ i 1)) c2 (list (get ps i) c1 env)))))))))))))
          ((= n 9)
           (fn (p1 p2 p3 p4 p5 p6 p7 p8 p9 ...)
             (let ((va (call* va-pack (...))) (c1 (cell p1 (get ps i) (ic-mut? (get ps i) env))) (c2 (cell p2 (get ps (+ i 1)) (ic-mut? (get ps (+ i 1)) env))) (c3 (cell p3 (get ps (+ i 2)) (ic-mut? (get ps (+ i 2)) env))) (c4 (cell p4 (get ps (+ i 3)) (ic-mut? (get ps (+ i 3)) env))) (c5 (cell p5 (get ps (+ i 4)) (ic-mut? (get ps (+ i 4)) env))) (c6 (cell p6 (get ps (+ i 5)) (ic-mut? (get ps (+ i 5)) env))) (c7 (cell p7 (get ps (+ i 6)) (ic-mut? (get ps (+ i 6)) env))) (c8 (cell p8 (get ps (+ i 7)) (ic-mut? (get ps (+ i 7)) env))) (c9 (cell p9 (get ps (+ i 8)) (ic-mut? (get ps (+ i 8)) env))))
               (ic-body body (list "..." va (list (get ps (+ i 8)) c9 (list (get ps (+ i 7)) c8 (list (get ps (+ i 6)) c7 (list (get ps (+ i 5)) c6 (list (get ps (+ i 4)) c5 (list (get ps (+ i 3)) c4 (list (get ps (+ i 2)) c3 (list (get ps (+ i 1)) c2 (list (get ps i) c1 env))))))))))))))
          (else (fail "interp: a function of more than nine parameters")))))

; The values of es[i..], the last passing all its values: a chain as ic-vals makes.
(define (ic-vals* es i env)
  (if (= i (len es))
      (ic-ev (get es i) env)
      (call* vals%cons (ic-ev (get es i) env) (ic-vals* es (+ i 1) env))))

; A call whose last argument passes all its values.
(define (ic-call* f es first env) (call* f (ic-vals* es first env)))
