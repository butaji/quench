(use "runtime.qc")
(use "parser.qc")
(def (same-tree a b)
  (if (and (= (rt-tag a) K-ARRAY) (= (rt-tag b) K-ARRAY))
    (and (same-tree (rt-car a) (rt-car b)) (same-tree (rt-cdr a) (rt-cdr b)))
    (rt-equal a b)))
(use "trees-check.qc")
(def (rejected text expected)
  (let (result (x-js-parse-whole (rt-sym text) (rt-sym "input.js") (rt-sym "script")))
    (and (= (rt-car result) (rt-sym "error")) (= (rt-cdr result) (rt-sym expected)))))

(def (eval-closed source)
  (let (tree (x-js-parse-whole (rt-sym source) (rt-sym "input.js") (rt-sym "script"))
        stmts (x-kid tree 1) first (x-kid stmts 0) e (x-kid first 1) vars (x-NO-VARS))
    (if (and (= (x-tag tree) (rt-sym "Script")) (x-pair? stmts) (= (rt-cdr stmts) RT-NIL)
             (= (x-tag first) (rt-sym "ExprStmt")) (x-numeric? e vars))
      (x-num-closed-value (x-num-ex e vars) -1 (rt-float 0)) RT-NIL)))
(def (equals-value text (expected num))
  (let (w (eval-closed text)) (and (!= w RT-NIL) (= (rt-bits w) (int expected)))))
(def (expression-check)
  (if (not (equals-value "2 + 3 * 4;" 14.0)) 1
      (not (equals-value "(-7 + 2) / 4;" -1.25)) 2
      (not (equals-value "0x100 / 2 + 0b11 * 2;" 134.0)) 3
      (not (equals-value "(2 + 4) / (5 - 3);" 3.0)) 4
      (not (= (eval-closed "a + 1;") RT-NIL)) 5
      (not (= (eval-closed "1; 2;") RT-NIL)) 6
      0))

(def (calc-fold p)
  (let (r (x-js-parse-whole (rt-sym p) (rt-sym "file.js") (rt-sym "script")))
    (x-folded-script r)))
(def (loop-check)
  (if (!= (calc-fold "let total = 0; for (let i=1; i<=10; i++) {total += i;} total;") 55) 11
      (!= (calc-fold "let s=7; let i=1; while (i<18) {s+=i; i+=2;} s;") 88) 12
      (!= (calc-fold "let s=0; for (let i=0; i<5; i++) { s+=3; } s;") 15) 13
      0))

(def (main args)
  (x-init)
  (let (code (tree-check) values (expression-check))
    (if code code
        (not (rejected "let x; let x;" "Identifier has already been declared")) 1
        (not (rejected "let = ;" "Unexpected token ';'")) 2
        (not (rejected "let x = 1__0;" "Invalid or unexpected token")) 3
        (!= (x-apply-num RT-TRUE 9 8) 17) 7
        (!= (x-apply-num RT-FALSE -3 7) -21) 8
        values values
        (loop-check))))
