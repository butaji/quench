; qc-interp.qc: QuenchCode's definition, an interpreter in mix's subject language over
; interp-core.qc (loaded first), which holds what QuenchCode shares with Lua. Its entry, (qi-run
; prog), runs program data (the forms as qc-read makes them) and gives the last form's value.
; Specialized to a program, it is that program again (the first projection): each guest form is
; the subject form doing its work, so the residual has the guest's own shape.

(define STRUCTURAL '("qi-ev" "qi-form" "qi-body" "qi-let" "qi-cond" "qi-logic" "qi-special" "qi-prim"
                     "qi-list" "qi-concat" "qi-define-or-exit" "qi-while" "qi-for" "ic-ev" "ic-body"))

(define (ic-ev e env) (qi-ev e env))
; A function's body, where (return e) leaves it with e: an escape only when the body returns, so
; a guest tail call stays one.
(define (ic-body body env)
  (if (qi-has? body 3 "return")
      (with-return (fn (k) (qi-body body 3 (list "%return" k env))))
      (qi-body body 3 env)))

; Whether a form headed by `name` occurs in e[i..] (quoted data aside).
(define (qi-has? e i name)
  (let ((hit #f))
    (while (and (not hit) (<= i (len e)))
      (let ((x (get e i)))
        (set! hit (and (= (kind x) "table") (not (= (get x 1) "quote"))
                       (or (= (get x 1) name) (qi-has? x 1 name)))))
      (set! i (+ i 1)))
    hit))
(define (ic-mut? name env) #t)

(define (qi-ev e env)
  (cond ((= (kind e) "table") (qi-form e env))
        ((= e "nil") nil)
        ((= (kind e) "string") (ic-var e env))
        (else e)))

; The forms e[i..] in order: the last one's value.
(define (qi-body e i env)
  (cond ((> i (len e)) nil)
        ((= i (len e)) (qi-ev (get e i) env))
        (else (qi-ev (get e i) env) (qi-body e (+ i 1) env))))

(define (qi-form e env)
  (let ((h (get e 1)))
    (cond ((and (= (kind h) "string") (not (ic-lookup env h)) (get QI-SPECIAL h)) (qi-special h e env))
          ((and (= (kind h) "string") (not (ic-lookup env h)) (get QI-PRIMS h)) (qi-prim h e env))
          (else (ic-call (qi-ev h env) e 2 env)))))

(define (qi-tags names)
  (let ((t (table)) (i 1))
    (while (<= i (len names))
      (put! t (get names i) #t)
      (set! i (+ i 1)))
    t))

(define QI-SPECIAL (qi-tags '("quote" "if" "cond" "and" "or" "do" "let" "set!" "while" "define" "fn"
                              "return" "break" "for" "send")))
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
        ((= h "set!") (ic-set (get e 2) (qi-ev (get e 3) env) env))
        ((= h "while") (qi-while e env))
        (else (qi-define-or-exit h e env))))

; (for (x start limit [step]) body...): Lua's numeric for, x a fresh cell each round.
(define (qi-for e env)
  (let ((h (get e 2)))
    (with-break
      (fn (k)
        (for (x (qi-ev (get h 2) env) (qi-ev (get h 3) env) (if (= (len h) 4) (qi-ev (get h 4) env) 1))
          (let ((c (cell x))) (qi-body e 3 (list (get h 1) c (list "%break" k env)))))))))

(define (qi-while e env)
  (if (qi-has? e 3 "break")
      (with-break (fn (k) (while (qi-ev (get e 2) env) (qi-body e 3 (list "%break" k env)))))
      (while (qi-ev (get e 2) env) (qi-body e 3 env))))

; The escapes: an environment entry "%return" (a function's) or "%break" (a loop's), which no
; guest name can shadow.
(define (qi-define-or-exit h e env)
  (cond ((= h "return") (let ((k (ic-lookup env "%return"))) (throw k (qi-body e 2 env))))
        ((= h "break") (let ((k (ic-lookup env "%break"))) (throw k nil)))
        ((= h "for") (qi-for e env))
        ((= h "send") (ic-method (qi-ev (get e 2) env) (get (get e 3) 2) e 4 env))
        ((= h "fn") (ic-fn (get e 2) 1 e env))
        ((= (kind (get e 2)) "table") (global-set! (get (get e 2) 1) (ic-fn (get e 2) 2 e env)))
        (else (global-set! (get e 2) (qi-ev (get e 3) env)))))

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

(define (qi-prim op e env)
  (let ((n (- (len e) 1)))
    (cond ((= op "list") (qi-list e env))
          ((= op "table") (table))
          ((= op "put!") (put! (ic-arg e 2 1 env) (ic-arg e 2 2 env) (ic-arg e 2 3 env)))
          ((= op "..") (qi-concat e env))
          ((= n 1) (ic-prim1 op (ic-arg e 2 1 env)))
          (else (ic-prim2 op (ic-arg e 2 1 env) (ic-arg e 2 2 env))))))

(define (qi-list e env)
  (let ((n (- (len e) 1)))
    (cond ((= n 0) (list))
          ((= n 1) (list (ic-arg e 2 1 env)))
          ((= n 2) (list (ic-arg e 2 1 env) (ic-arg e 2 2 env)))
          ((= n 3) (list (ic-arg e 2 1 env) (ic-arg e 2 2 env) (ic-arg e 2 3 env)))
          ((= n 4) (list (ic-arg e 2 1 env) (ic-arg e 2 2 env) (ic-arg e 2 3 env) (ic-arg e 2 4 env)))
          ((= n 5) (list (ic-arg e 2 1 env) (ic-arg e 2 2 env) (ic-arg e 2 3 env) (ic-arg e 2 4 env) (ic-arg e 2 5 env)))
          ((= n 6) (list (ic-arg e 2 1 env) (ic-arg e 2 2 env) (ic-arg e 2 3 env) (ic-arg e 2 4 env) (ic-arg e 2 5 env) (ic-arg e 2 6 env)))
          ((= n 7) (list (ic-arg e 2 1 env) (ic-arg e 2 2 env) (ic-arg e 2 3 env) (ic-arg e 2 4 env) (ic-arg e 2 5 env) (ic-arg e 2 6 env) (ic-arg e 2 7 env)))
          ((= n 8) (list (ic-arg e 2 1 env) (ic-arg e 2 2 env) (ic-arg e 2 3 env) (ic-arg e 2 4 env) (ic-arg e 2 5 env) (ic-arg e 2 6 env) (ic-arg e 2 7 env) (ic-arg e 2 8 env)))
          ((= n 9) (list (ic-arg e 2 1 env) (ic-arg e 2 2 env) (ic-arg e 2 3 env) (ic-arg e 2 4 env) (ic-arg e 2 5 env) (ic-arg e 2 6 env) (ic-arg e 2 7 env) (ic-arg e 2 8 env) (ic-arg e 2 9 env)))
          ((= n 10) (list (ic-arg e 2 1 env) (ic-arg e 2 2 env) (ic-arg e 2 3 env) (ic-arg e 2 4 env) (ic-arg e 2 5 env) (ic-arg e 2 6 env) (ic-arg e 2 7 env) (ic-arg e 2 8 env) (ic-arg e 2 9 env) (ic-arg e 2 10 env)))
          ((= n 11) (list (ic-arg e 2 1 env) (ic-arg e 2 2 env) (ic-arg e 2 3 env) (ic-arg e 2 4 env) (ic-arg e 2 5 env) (ic-arg e 2 6 env) (ic-arg e 2 7 env) (ic-arg e 2 8 env) (ic-arg e 2 9 env) (ic-arg e 2 10 env) (ic-arg e 2 11 env)))
          ((= n 12) (list (ic-arg e 2 1 env) (ic-arg e 2 2 env) (ic-arg e 2 3 env) (ic-arg e 2 4 env) (ic-arg e 2 5 env) (ic-arg e 2 6 env) (ic-arg e 2 7 env) (ic-arg e 2 8 env) (ic-arg e 2 9 env) (ic-arg e 2 10 env) (ic-arg e 2 11 env) (ic-arg e 2 12 env)))
          ((= n 13) (list (ic-arg e 2 1 env) (ic-arg e 2 2 env) (ic-arg e 2 3 env) (ic-arg e 2 4 env) (ic-arg e 2 5 env) (ic-arg e 2 6 env) (ic-arg e 2 7 env) (ic-arg e 2 8 env) (ic-arg e 2 9 env) (ic-arg e 2 10 env) (ic-arg e 2 11 env) (ic-arg e 2 12 env) (ic-arg e 2 13 env)))
          ((= n 14) (list (ic-arg e 2 1 env) (ic-arg e 2 2 env) (ic-arg e 2 3 env) (ic-arg e 2 4 env) (ic-arg e 2 5 env) (ic-arg e 2 6 env) (ic-arg e 2 7 env) (ic-arg e 2 8 env) (ic-arg e 2 9 env) (ic-arg e 2 10 env) (ic-arg e 2 11 env) (ic-arg e 2 12 env) (ic-arg e 2 13 env) (ic-arg e 2 14 env)))
          ((= n 15) (list (ic-arg e 2 1 env) (ic-arg e 2 2 env) (ic-arg e 2 3 env) (ic-arg e 2 4 env) (ic-arg e 2 5 env) (ic-arg e 2 6 env) (ic-arg e 2 7 env) (ic-arg e 2 8 env) (ic-arg e 2 9 env) (ic-arg e 2 10 env) (ic-arg e 2 11 env) (ic-arg e 2 12 env) (ic-arg e 2 13 env) (ic-arg e 2 14 env) (ic-arg e 2 15 env)))
          ((= n 16) (list (ic-arg e 2 1 env) (ic-arg e 2 2 env) (ic-arg e 2 3 env) (ic-arg e 2 4 env) (ic-arg e 2 5 env) (ic-arg e 2 6 env) (ic-arg e 2 7 env) (ic-arg e 2 8 env) (ic-arg e 2 9 env) (ic-arg e 2 10 env) (ic-arg e 2 11 env) (ic-arg e 2 12 env) (ic-arg e 2 13 env) (ic-arg e 2 14 env) (ic-arg e 2 15 env) (ic-arg e 2 16 env)))
          (else (fail "qi: a list of more than 16 items")))))

; (.. a b ...): one concatenation of all its operands.
(define (qi-concat e env)
  (let ((n (- (len e) 1)))
    (cond ((= n 2) (.. (ic-arg e 2 1 env) (ic-arg e 2 2 env)))
          ((= n 3) (.. (ic-arg e 2 1 env) (ic-arg e 2 2 env) (ic-arg e 2 3 env)))
          ((= n 4) (.. (ic-arg e 2 1 env) (ic-arg e 2 2 env) (ic-arg e 2 3 env) (ic-arg e 2 4 env)))
          ((= n 5) (.. (ic-arg e 2 1 env) (ic-arg e 2 2 env) (ic-arg e 2 3 env) (ic-arg e 2 4 env) (ic-arg e 2 5 env)))
          ((= n 6) (.. (ic-arg e 2 1 env) (ic-arg e 2 2 env) (ic-arg e 2 3 env) (ic-arg e 2 4 env) (ic-arg e 2 5 env) (ic-arg e 2 6 env)))
          ((= n 7) (.. (ic-arg e 2 1 env) (ic-arg e 2 2 env) (ic-arg e 2 3 env) (ic-arg e 2 4 env) (ic-arg e 2 5 env) (ic-arg e 2 6 env) (ic-arg e 2 7 env)))
          (else (fail "qi: a concatenation of more than 7 operands")))))

; The program's forms in order: the last one's value.
(define (qi-run prog) (qi-body prog 1 nil))
