; qc-interp.qc: a QuenchCode interpreter written in mix's subject language. Its entry, (qi-run
; prog), runs program data (the forms as qc-read makes them) and gives the last form's value.
; Specialized to a program, it is that program again (the first projection): a local is a cell,
; so a residual variable; a global is a VM global; each guest form is the subject form doing
; its work, so the residual has the guest's own shape.
;
; An environment is a static list (name cell rest), nil when empty. Functions take up to
; MAX-ARITY parameters, and calls as many arguments.

(define STRUCTURAL '("qi-ev" "qi-form" "qi-body" "qi-let" "qi-cond" "qi-logic" "qi-lookup" "qi-fn"
                     "qi-call" "qi-special" "qi-prim" "qi-list"))

(define (qi-lookup env name)
  (cond ((not env) nil)
        ((= (get env 1) name) (get env 2))
        (else (qi-lookup (get env 3) name))))

(define (qi-ev e env)
  (cond ((= (kind e) "table") (qi-form e env))
        ((= e "nil") nil)
        ((= (kind e) "string") (qi-var e env))
        (else e)))

(define (qi-var x env)
  (let ((c (qi-lookup env x)))
    (if c (cell-get c) (global-get x))))

; The forms e[i..] in order: the last one's value.
(define (qi-body e i env)
  (cond ((> i (len e)) nil)
        ((= i (len e)) (qi-ev (get e i) env))
        (else (qi-ev (get e i) env) (qi-body e (+ i 1) env))))

(define (qi-form e env)
  (let ((h (get e 1)))
    (cond ((and (= (kind h) "string") (not (qi-lookup env h)) (get QI-SPECIAL h)) (qi-special h e env))
          ((and (= (kind h) "string") (not (qi-lookup env h)) (get QI-PRIMS h)) (qi-prim h e env))
          (else (qi-call (qi-ev h env) e env)))))

(define (qi-tags names)
  (let ((t (table)) (i 1))
    (while (<= i (len names))
      (put! t (get names i) #t)
      (set! i (+ i 1)))
    t))

(define QI-SPECIAL (qi-tags '("quote" "if" "cond" "and" "or" "do" "let" "set!" "while" "define" "fn")))
(define QI-PRIMS (qi-tags '("+" "-" "*" "/" "//" "%" "^" "&" "|" "~" "<<" ">>" "=" "<" "<=" ">" ">="
                            "not" "len" "get" "put!" ".." "list" "table")))

(define (qi-special h e env)
  (cond ((= h "quote") (get e 2))
        ((= h "if") (if (qi-ev (get e 2) env) (qi-ev (get e 3) env) (qi-body e 4 env)))
        ((= h "cond") (qi-cond e 2 env))
        ((= h "and") (qi-logic #t e 2 env))
        ((= h "or") (qi-logic #f e 2 env))
        ((= h "do") (qi-body e 2 env))
        ((= h "let") (qi-let (get e 2) 1 e env))
        ((= h "set!") (qi-set (get e 2) (qi-ev (get e 3) env) env))
        ((= h "while") (while (qi-ev (get e 2) env) (qi-body e 3 env)))
        (else (qi-define-or-fn h e env))))

(define (qi-define-or-fn h e env)
  (cond ((= h "fn") (qi-fn (get e 2) 1 e env))
        ((= (kind (get e 2)) "table") (global-set! (get (get e 2) 1) (qi-fn (get e 2) 2 e env)))
        (else (global-set! (get e 2) (qi-ev (get e 3) env)))))

(define (qi-set x v env)
  (let ((c (qi-lookup env x)))
    (if c (cell-set! c v) (global-set! x v))))

(define (qi-cond e i env)
  (cond ((> i (len e)) nil)
        ((= (get (get e i) 1) "else") (qi-body (get e i) 2 env))
        (else (if (qi-ev (get (get e i) 1) env) (qi-body (get e i) 2 env) (qi-cond e (+ i 1) env)))))

(define (qi-logic all e i env)
  (cond ((> i (len e)) all)
        ((= i (len e)) (qi-ev (get e i) env))
        (all (and (qi-ev (get e i) env) (qi-logic all e (+ i 1) env)))
        (else (or (qi-ev (get e i) env) (qi-logic all e (+ i 1) env)))))

; Sequential bindings: each a new cell.
(define (qi-let bs i e env)
  (if (> i (len bs))
      (qi-body e 3 env)
      (let ((c (cell (qi-ev (get (get bs i) 2) env))))
        (qi-let bs (+ i 1) e (list (get (get bs i) 1) c env)))))

; The closure of a function with parameters ps[i..] and body e[3..].
(define (qi-fn ps i e env)
  (let ((n (- (len ps) (- i 1))) (p1 (get ps i)) (p2 (get ps (+ i 1))) (p3 (get ps (+ i 2))))
    (cond ((= n 0) (fn () (qi-body e 3 env)))
          ((= n 1) (fn (a) (let ((ca (cell a))) (qi-body e 3 (list p1 ca env)))))
          ((= n 2) (fn (a b) (let ((ca (cell a)) (cb (cell b)))
                               (qi-body e 3 (list p2 cb (list p1 ca env))))))
          ((= n 3) (fn (a b c) (let ((ca (cell a)) (cb (cell b)) (cc (cell c)))
                                 (qi-body e 3 (list p3 cc (list p2 cb (list p1 ca env)))))))
          (else (fail "qi: a function of more than three parameters")))))

(define (qi-arg e i env) (qi-ev (get e (+ i 1)) env))

(define (qi-call f e env)
  (let ((n (- (len e) 1)))
    (cond ((= n 0) (f))
          ((= n 1) (f (qi-arg e 1 env)))
          ((= n 2) (f (qi-arg e 1 env) (qi-arg e 2 env)))
          ((= n 3) (f (qi-arg e 1 env) (qi-arg e 2 env) (qi-arg e 3 env)))
          ((= n 4) (f (qi-arg e 1 env) (qi-arg e 2 env) (qi-arg e 3 env) (qi-arg e 4 env)))
          (else (fail "qi: a call of more than four arguments")))))

(define (qi-prim op e env)
  (let ((n (- (len e) 1)))
    (cond ((= op "list") (qi-list e env))
          ((= op "table") (table))
          ((= op "put!") (put! (qi-arg e 1 env) (qi-arg e 2 env) (qi-arg e 3 env)))
          ((= n 1) (qi-prim1 op (qi-arg e 1 env)))
          ((= n 2) (qi-prim2 op (qi-arg e 1 env) (qi-arg e 2 env)))
          (else (.. (qi-arg e 1 env) (qi-arg e 2 env) (qi-arg e 3 env))))))

(define (qi-list e env)
  (let ((n (- (len e) 1)))
    (cond ((= n 0) (list))
          ((= n 1) (list (qi-arg e 1 env)))
          ((= n 2) (list (qi-arg e 1 env) (qi-arg e 2 env)))
          ((= n 3) (list (qi-arg e 1 env) (qi-arg e 2 env) (qi-arg e 3 env)))
          (else (fail "qi: a list of more than three items")))))

(define (qi-prim1 op a)
  (cond ((= op "not") (not a))
        ((= op "-") (- a))
        ((= op "len") (len a))
        (else (~ a))))

(define (qi-prim2 op a b)
  (cond ((= op "+") (+ a b)) ((= op "-") (- a b)) ((= op "*") (* a b)) ((= op "/") (/ a b))
        ((= op "//") (// a b)) ((= op "%") (% a b)) ((= op "^") (^ a b)) ((= op "&") (& a b))
        ((= op "|") (| a b)) ((= op "~") (~ a b)) ((= op "<<") (<< a b)) ((= op ">>") (>> a b))
        ((= op "=") (= a b)) ((= op "<") (< a b)) ((= op "<=") (<= a b)) ((= op ">") (> a b))
        ((= op ">=") (>= a b)) ((= op "get") (get a b))
        (else (.. a b))))

; The program's forms in order: the last one's value.
(define (qi-run prog) (qi-body prog 1 nil))
