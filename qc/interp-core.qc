;; legacy: mutates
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

(define STRUCTURAL '("ic-lookup" "ic-has?" "ic-extend" "ic-facts" "ic-vals" "ic-vals*" "ic-params" "ic-bind"))

; env extended by `name` bound to `val`. Each entry carries the facts of the chunk it is in
; (its fourth item, nil for a language that states none), so they are found with no walk.
(define (ic-extend env name val) (list name val env (ic-facts env)))
(define (ic-facts env) (if env (get env 4) nil))

(define (ic-lookup env name)
  (cond ((not env) nil)
        ((= (get env 1) name) (get env 2))
        (else (ic-lookup (get env 3) name))))

; Whether `name` is bound in env: a walk over the names alone, so a test on it is static where the
; entry's value (a cell) is not. A binder decides its env's shape with this, never with ic-lookup.
(define (ic-has? env name)
  (cond ((not env) #f)
        ((= (get env 1) name) #t)
        (else (ic-has? (get env 3) name))))

(define (ic-var x env)
  (let ((c (ic-lookup env x)))
    (if c (cell-get c) (global-get x))))

(define (ic-set x v env)
  (let ((c (ic-lookup env x)))
    (if c (cell-set! c v) (global-set! x v))))

; The closure of a function with parameters ps[i..] and body `body`: each parameter a cell, the
; environment extended in order (fn-cells: mix-resolve.qc).
(define (ic-fn ps i body env)
  (let ((params (ic-params ps i env)))
    (fn-cells params #f (fn (cs) (ic-body body (ic-bind params cs 1 env))))))

; A vararg function: as ic-fn, and its varargs bound to "..." in the environment, one value that
; specialization makes the function's own (...).
(define (ic-fn-va ps i body env)
  (let ((params (ic-params ps i env)))
    (fn-cells params #t
      (fn (cs ...)
        (let ((va (call* va-pack (...))))
          (ic-body body (ic-extend (ic-bind params cs 1 env) "..." va)))))))

; The fixed parameters ps[i..] (a trailing "..." is QuenchCode's vararg mark) as the static list
; (name mut rest).
(define (ic-params ps i env)
  (if (or (> i (len ps)) (= (get ps i) "..."))
      nil
      (list (get ps i) (ic-mut? (get ps i) env) (ic-params ps (+ i 1) env))))

; env extended by each parameter of `params` bound to its cell cs[j..], in order.
(define (ic-bind params cs j env)
  (if (not params) env (ic-bind (get params 3) cs (+ j 1) (ic-extend env (get params 1) (get cs j)))))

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
        ((= op "int+") (int+ a b)) ((= op "int-") (int- a b)) ((= op "int*") (int* a b)) ((= op "float/") (float/ a b))
        ((= op "//") (// a b)) ((= op "%") (% a b)) ((= op "^") (^ a b)) ((= op "&") (& a b))
        ((= op "|") (| a b)) ((= op "~") (~ a b)) ((= op "<<") (<< a b)) ((= op ">>") (>> a b))
        ((= op "=") (= a b)) ((= op "<") (< a b)) ((= op "<=") (<= a b)) ((= op ">") (> a b))
        ((= op ">=") (>= a b)) ((= op "get") (get a b))
        (else (.. a b))))

; A method call o:name(args) with arguments es[first..]: o evaluated once, then the arguments.
(define (ic-method o name es first env) (call* send%of o name (ic-vals es first env)))

; The values of es[i..], the last passing all its values: a chain as ic-vals makes.
(define (ic-vals* es i env)
  (if (= i (len es))
      (ic-ev (get es i) env)
      (call* vals%cons (ic-ev (get es i) env) (ic-vals* es (+ i 1) env))))

; A call whose last argument passes all its values.
(define (ic-call* f es first env) (call* f (ic-vals* es first env)))
