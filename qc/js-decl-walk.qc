; Shared declaration walk for the JS interpreter and fast compiler. Consumers define
; js-hoist-decl(stmt, env, flag), which applies their declaration-specific effect.
(define (js-hoist-stmts stmts i env flag)
  (if (or (not stmts) (> i (len stmts))) env
      (js-hoist-stmts stmts (+ i 1) (js-hoist-stmt (get stmts i) env flag) flag)))

(define (js-hoist-cases cases i env flag)
  (if (> i (len cases)) env
      (js-hoist-cases cases (+ i 1) (js-hoist-stmts (get (get cases i) 3) 1 env flag) flag)))

(define (js-hoist-stmt s env flag)
  (if (not s) env
      (let ((tag (get s 1)))
        (cond ((or (= tag "VarDecl") (= tag "FuncDecl") (= tag "With")) (js-hoist-decl s env flag))
              ((= tag "Block") (js-hoist-stmts (get s 2) 1 env flag))
              ((= tag "If") (js-hoist-stmt (get s 4) (js-hoist-stmt (get s 3) env flag) flag))
              ((or (= tag "While") (= tag "Labeled")) (js-hoist-stmt (get s 3) env flag))
              ((= tag "DoWhile") (js-hoist-stmt (get s 2) env flag))
              ((or (= tag "For") (= tag "ForIn") (= tag "ForOf"))
               (let ((init (get s 2)) (body-i (if (= tag "For") 5 4)))
                 (js-hoist-stmt (get s body-i) (if (and init (= (get init 1) "VarDecl")) (js-hoist-decl init env flag) env) flag)))
              ((= tag "Switch") (js-hoist-cases (get s 3) 1 env flag))
              ((= tag "Try") (js-hoist-stmts (get s 5) 1 (js-hoist-stmts (get s 4) 1 (js-hoist-stmts (get s 2) 1 env flag) flag) flag))
              (else env)))))

(define (js-direct-call? callee opt target)
  (and (not (= opt 1)) (= (kind callee) "table")
       (= (get callee 1) "Ident") (= (get callee 2) target)))

; Search nested expressions too, including arguments of an indirect call.
; The compiler needs every arguments reference. Only a possible direct
; eval call requires a scope for declarations introduced at run time.
(define (js-uses-ident? node target calls-only)
  (and (= (kind node) "table")
       (or (if calls-only
               (and (= (get node 1) "Call") (js-direct-call? (get node 2) (get node 4) target))
               (and (= (get node 1) "Ident") (= (get node 2) target)))
           (js-uses-ident-list? node 1 target calls-only))))

(define (js-uses-ident-list? node i target calls-only)
  (and (<= i (len node))
       (or (js-uses-ident? (get node i) target calls-only)
           (js-uses-ident-list? node (+ i 1) target calls-only))))
