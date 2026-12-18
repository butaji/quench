; interp-core.qc: what QuenchCode's and Lua's interpreters share, in mix's subject language. Both
; languages run on one VM, so their operations are the same primitives: a local is a cell (a
; residual variable once specialized), a global a VM global, a function a closure whose
; parameters are cells, a call a call, arithmetic and indexing the VM's own.
;
; Each language provides the two hooks the core calls: (ic-ev e env), its expression, and
; (ic-body body env), a function's body run in its environment (Lua's catches return there).
;
; An environment is a static list (name cell rest), nil when empty. Functions take up to eight
; parameters, calls up to eight arguments.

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
; environment binding p1 innermost-last as a let does.
(define (ic-fn ps i body env)
  (let ((n (- (len ps) (- i 1))))
    (cond ((= n 0) (fn () (ic-body body env)))
          ((= n 1) (fn (a) (let ((ca (cell a)))
                       (ic-body body (list (get ps i) ca env)))))
          ((= n 2) (fn (a b) (let ((ca (cell a)) (cb (cell b)))
                       (ic-body body (list (get ps (+ i 1)) cb (list (get ps i) ca env))))))
          ((= n 3) (fn (a b c) (let ((ca (cell a)) (cb (cell b)) (cc (cell c)))
                       (ic-body body (list (get ps (+ i 2)) cc (list (get ps (+ i 1)) cb (list (get ps i) ca env)))))))
          ((= n 4) (fn (a b c d) (let ((ca (cell a)) (cb (cell b)) (cc (cell c)) (cd (cell d)))
                       (ic-body body (list (get ps (+ i 3)) cd (list (get ps (+ i 2)) cc (list (get ps (+ i 1)) cb (list (get ps i) ca env))))))))
          ((= n 5) (fn (a b c d e) (let ((ca (cell a)) (cb (cell b)) (cc (cell c)) (cd (cell d)) (ce (cell e)))
                       (ic-body body (list (get ps (+ i 4)) ce (list (get ps (+ i 3)) cd (list (get ps (+ i 2)) cc (list (get ps (+ i 1)) cb (list (get ps i) ca env)))))))))
          ((= n 6) (fn (a b c d e f) (let ((ca (cell a)) (cb (cell b)) (cc (cell c)) (cd (cell d)) (ce (cell e)) (cf (cell f)))
                       (ic-body body (list (get ps (+ i 5)) cf (list (get ps (+ i 4)) ce (list (get ps (+ i 3)) cd (list (get ps (+ i 2)) cc (list (get ps (+ i 1)) cb (list (get ps i) ca env))))))))))
          ((= n 7) (fn (a b c d e f g) (let ((ca (cell a)) (cb (cell b)) (cc (cell c)) (cd (cell d)) (ce (cell e)) (cf (cell f)) (cg (cell g)))
                       (ic-body body (list (get ps (+ i 6)) cg (list (get ps (+ i 5)) cf (list (get ps (+ i 4)) ce (list (get ps (+ i 3)) cd (list (get ps (+ i 2)) cc (list (get ps (+ i 1)) cb (list (get ps i) ca env)))))))))))
          ((= n 8) (fn (a b c d e f g h) (let ((ca (cell a)) (cb (cell b)) (cc (cell c)) (cd (cell d)) (ce (cell e)) (cf (cell f)) (cg (cell g)) (ch (cell h)))
                       (ic-body body (list (get ps (+ i 7)) ch (list (get ps (+ i 6)) cg (list (get ps (+ i 5)) cf (list (get ps (+ i 4)) ce (list (get ps (+ i 3)) cd (list (get ps (+ i 2)) cc (list (get ps (+ i 1)) cb (list (get ps i) ca env))))))))))))
          (else (fail "interp: a function of more than 8 parameters")))))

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
          (else (fail "interp: a call of more than 8 arguments")))))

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
