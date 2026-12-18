; interp-core.qc: what QuenchCode's and Lua's interpreters share, in mix's subject language. Both
; languages run on one VM, so their operations are the same primitives: a local is a cell (a
; residual variable once specialized), a global a VM global, a function a closure whose
; parameters are cells, a call a call, arithmetic and indexing the VM's own.
;
; Each language provides the two hooks the core calls: (ic-ev e env), its expression, and
; (ic-body body env), a function's body run in its environment (Lua's catches return there).
;
; An environment is a static list (name cell rest), nil when empty. Functions take up to three
; parameters, calls up to four arguments.

(define STRUCTURAL '("ic-lookup"))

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
             (let ((c1 (cell p1)))
               (ic-body body (list (get ps (+ i 0)) c1 env)))))
          ((= n 2)
           (fn (p1 p2)
             (let ((c1 (cell p1)) (c2 (cell p2)))
               (ic-body body (list (get ps (+ i 1)) c2 (list (get ps (+ i 0)) c1 env))))))
          ((= n 3)
           (fn (p1 p2 p3)
             (let ((c1 (cell p1)) (c2 (cell p2)) (c3 (cell p3)))
               (ic-body body (list (get ps (+ i 2)) c3 (list (get ps (+ i 1)) c2 (list (get ps (+ i 0)) c1 env)))))))
          ((= n 4)
           (fn (p1 p2 p3 p4)
             (let ((c1 (cell p1)) (c2 (cell p2)) (c3 (cell p3)) (c4 (cell p4)))
               (ic-body body (list (get ps (+ i 3)) c4 (list (get ps (+ i 2)) c3 (list (get ps (+ i 1)) c2 (list (get ps (+ i 0)) c1 env))))))))
          ((= n 5)
           (fn (p1 p2 p3 p4 p5)
             (let ((c1 (cell p1)) (c2 (cell p2)) (c3 (cell p3)) (c4 (cell p4)) (c5 (cell p5)))
               (ic-body body (list (get ps (+ i 4)) c5 (list (get ps (+ i 3)) c4 (list (get ps (+ i 2)) c3 (list (get ps (+ i 1)) c2 (list (get ps (+ i 0)) c1 env)))))))))
          ((= n 6)
           (fn (p1 p2 p3 p4 p5 p6)
             (let ((c1 (cell p1)) (c2 (cell p2)) (c3 (cell p3)) (c4 (cell p4)) (c5 (cell p5)) (c6 (cell p6)))
               (ic-body body (list (get ps (+ i 5)) c6 (list (get ps (+ i 4)) c5 (list (get ps (+ i 3)) c4 (list (get ps (+ i 2)) c3 (list (get ps (+ i 1)) c2 (list (get ps (+ i 0)) c1 env))))))))))
          ((= n 7)
           (fn (p1 p2 p3 p4 p5 p6 p7)
             (let ((c1 (cell p1)) (c2 (cell p2)) (c3 (cell p3)) (c4 (cell p4)) (c5 (cell p5)) (c6 (cell p6)) (c7 (cell p7)))
               (ic-body body (list (get ps (+ i 6)) c7 (list (get ps (+ i 5)) c6 (list (get ps (+ i 4)) c5 (list (get ps (+ i 3)) c4 (list (get ps (+ i 2)) c3 (list (get ps (+ i 1)) c2 (list (get ps (+ i 0)) c1 env)))))))))))
          ((= n 8)
           (fn (p1 p2 p3 p4 p5 p6 p7 p8)
             (let ((c1 (cell p1)) (c2 (cell p2)) (c3 (cell p3)) (c4 (cell p4)) (c5 (cell p5)) (c6 (cell p6)) (c7 (cell p7)) (c8 (cell p8)))
               (ic-body body (list (get ps (+ i 7)) c8 (list (get ps (+ i 6)) c7 (list (get ps (+ i 5)) c6 (list (get ps (+ i 4)) c5 (list (get ps (+ i 3)) c4 (list (get ps (+ i 2)) c3 (list (get ps (+ i 1)) c2 (list (get ps (+ i 0)) c1 env))))))))))))
          ((= n 9)
           (fn (p1 p2 p3 p4 p5 p6 p7 p8 p9)
             (let ((c1 (cell p1)) (c2 (cell p2)) (c3 (cell p3)) (c4 (cell p4)) (c5 (cell p5)) (c6 (cell p6)) (c7 (cell p7)) (c8 (cell p8)) (c9 (cell p9)))
               (ic-body body (list (get ps (+ i 8)) c9 (list (get ps (+ i 7)) c8 (list (get ps (+ i 6)) c7 (list (get ps (+ i 5)) c6 (list (get ps (+ i 4)) c5 (list (get ps (+ i 3)) c4 (list (get ps (+ i 2)) c3 (list (get ps (+ i 1)) c2 (list (get ps (+ i 0)) c1 env)))))))))))))
          (else (fail "interp: a function of more than nine parameters")))))

; Argument i of a call whose arguments are es[first..].
(define (ic-arg es first i env) (ic-ev (get es (+ first (- i 1))) env))

(define (ic-call f es first env)
  (let ((n (- (len es) (- first 1))))
    (cond ((= n 0) (f))
          ((= n 1) (f (ic-arg es first 1 env)))
          ((= n 2) (f (ic-arg es first 1 env) (ic-arg es first 2 env)))
          ((= n 3) (f (ic-arg es first 1 env) (ic-arg es first 2 env) (ic-arg es first 3 env)))
          ((= n 4) (f (ic-arg es first 1 env) (ic-arg es first 2 env) (ic-arg es first 3 env) (ic-arg es first 4 env)))
          ((= n 5) (f (ic-arg es first 1 env) (ic-arg es first 2 env) (ic-arg es first 3 env) (ic-arg es first 4 env) (ic-arg es first 5 env)))
          ((= n 6) (f (ic-arg es first 1 env) (ic-arg es first 2 env) (ic-arg es first 3 env) (ic-arg es first 4 env) (ic-arg es first 5 env) (ic-arg es first 6 env)))
          ((= n 7) (f (ic-arg es first 1 env) (ic-arg es first 2 env) (ic-arg es first 3 env) (ic-arg es first 4 env) (ic-arg es first 5 env) (ic-arg es first 6 env) (ic-arg es first 7 env)))
          ((= n 8) (f (ic-arg es first 1 env) (ic-arg es first 2 env) (ic-arg es first 3 env) (ic-arg es first 4 env) (ic-arg es first 5 env) (ic-arg es first 6 env) (ic-arg es first 7 env) (ic-arg es first 8 env)))
          ((= n 9) (f (ic-arg es first 1 env) (ic-arg es first 2 env) (ic-arg es first 3 env) (ic-arg es first 4 env) (ic-arg es first 5 env) (ic-arg es first 6 env) (ic-arg es first 7 env) (ic-arg es first 8 env) (ic-arg es first 9 env)))
          (else (fail "interp: a call of more than nine arguments")))))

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
(define (ic-method o name es first env)
  (let ((n (- (len es) (- first 1))))
    (cond ((= n 0) (method o name))
          ((= n 1) (method o name (ic-arg es first 1 env)))
          ((= n 2) (method o name (ic-arg es first 1 env) (ic-arg es first 2 env)))
          ((= n 3) (method o name (ic-arg es first 1 env) (ic-arg es first 2 env) (ic-arg es first 3 env)))
          (else (fail "interp: a method call of more than three arguments")))))
