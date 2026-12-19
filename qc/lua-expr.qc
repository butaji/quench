;; legacy: mutates
; lua-expr.qc: Lua expressions. `(lc-expr e r)` puts e's value in register r, writing r only
; after reading every operand unless r is the top temporary; `(lc-test e jump-if)` compiles e as a
; condition: the jumps it returns are taken when e's truthiness is jump-if.

(define (lc-expr e r)
  (let ((outer lc-line))
    (lc-set-line e)
    ((get LC-EXPR (get e 1)) e r)
    (lc-set-line-value outer)))

; e's register: a local's own, or a fresh temporary holding its value.
(define (lc-operand e)
  (let ((v (if (= (get e 1) "name") (lc-resolve (get e 3)) LC-GLOBAL)))
    (if (lc-local? v)
        v
        (let ((r (lc-temp)))
          (lc-expr e r)
          r))))

; Builds e at a base register with (build e base): r itself when it is the top temporary, else
; a fresh one moved to r.
(define (lc-at e r build)
  (if (lc-top? r)
      (build e r)
      (let ((m (lc-mark)) (b (lc-temp)))
        (build e b)
        (emit lc-p "Move" r b 0 0)
        (lc-restore m))))

(define (lc-value-const n) (lc-const (get n 3)))

; ---- names ----

(define (lc-name e r)
  (let ((v (lc-resolve (get e 3))))
    (cond ((= v LC-GLOBAL) (emit lc-p "GetGlobal" r (lc-value-const e) 0 (lc-site)))
          ((lc-local? v) (if (not (= v r)) (emit lc-p "Move" r v 0 0)))
          (else (emit lc-p "GetUpval" r (- v LC-UPVAL) 0 0)))))

; ---- constants ----

(define (lc-int e r)
  (if (lc-imm? e)
      (emit lc-p "LoadI" r (get e 3) 0 0)
      (emit lc-p "LoadK" r (lc-value-const e) 0 0)))

(define (lc-k e r) (emit lc-p "LoadK" r (lc-value-const e) 0 0))

; ---- indexing: a string key is a field (GetField at a site), a small integer an immediate ----

(define (lc-index e r)
  (let ((m (lc-mark)) (obj (lc-operand (get e 3))) (key (lc-folded (get e 4))) (pc nil))
    (set! pc (cond ((= (get key 1) "str") (emit lc-p "GetField" r obj (lc-value-const key) (lc-site)))
                   ((lc-imm? key) (emit lc-p "GetIndexI" r obj (get key 3) 0))
                   (else (emit lc-p "GetIndex" r obj (lc-operand key) 0))))
    (lc-note pc LC-SLOT-OBJECT (lc-info (get e 3)))
    (lc-restore m)))

; ---- arithmetic: folded when constant, else one op, with an immediate or constant operand when
; one applies ----

(define (lc-arith e r)
  (let ((f (lc-folded e)))
    (if (lc-number? f)
        (lc-expr f r)
        (let ((m (lc-mark)) (op (get e 1)) (l (lc-folded (get e 3))) (rr (lc-folded (get e 4))))
          (lc-arith-op op l rr r)
          (lc-restore m)))))

; Notes the operands x (in the instruction's first register) and y (its second) of the instruction at pc.
(define (lc-operands-note pc x y)
  (lc-note pc LC-SLOT-OBJECT (lc-info x))
  (lc-note pc LC-SLOT-SECOND (lc-info y)))

(define (lc-arith-op op l rr r)
  (cond ((and (= op "+") (lc-imm? rr)) (lc-operands-note (emit lc-p "AddI" r (lc-operand l) (get rr 3) 0) l nil))
        ((and (= op "+") (lc-imm? l)) (lc-operands-note (emit lc-p "AddI" r (lc-operand rr) (get l 3) 0) rr nil))
        ((and (= op "-") (lc-imm? rr) (> (get rr 3) LC-IMM-MIN))
         (lc-operands-note (emit lc-p "AddI" r (lc-operand l) (- (get rr 3)) 0) l nil))
        ((and (get LC-WITH-K op) (lc-number? rr))
         (lc-operands-note (emit lc-p (get LC-WITH-K op) r (lc-operand l) (lc-value-const rr) 0) l nil))
        ((and (or (= op "+") (= op "*")) (lc-number? l))
         (lc-operands-note (emit lc-p (get LC-WITH-K op) r (lc-operand rr) (lc-value-const l) 0) rr nil))
        (else (let ((a (lc-operand l)) (b (lc-operand rr)))
                (lc-operands-note (emit lc-p (get LC-BINARY op) r a b 0) l rr)))))

(define (lc-unary e r)
  (let ((f (lc-folded e)))
    (if (lc-number? f)
        (lc-expr f r)
        (let ((m (lc-mark)))
          (lc-operands-note (emit lc-p (get LC-UNARY (get e 1)) r (lc-operand (get e 3)) 0 0) (get e 3) nil)
          (lc-restore m)))))

; ---- constant folding, as lcode.c's constfolding: numbers only, no division by zero, no NaN
; or zero float results (which would lose -0); bitwise ops on integers only. A folded node is
; rewritten in place, so it folds once ----

(define (lc-folded n)
  (let ((fold (get LC-FOLD (get n 1))))
    (if fold (fold n) n)))

(define (lc-rewrite n v)
  (if (and (= (kind v) "float") (or (not (= v v)) (= v 0)))
      n
      (do (if (= (kind v) "float") (put! n 1 "float") (put! n 1 "int"))
          (put! n 3 v)
          (put! n 4 nil)
          n)))

(define (lc-fold-binary n f ints-only)
  (let ((l (lc-folded (get n 3))) (r (lc-folded (get n 4))))
    (if (and (lc-number? l) (lc-number? r)
             (or (not ints-only) (and (lc-int? l) (lc-int? r))))
        (lc-rewrite n (f (get l 3) (get r 3)))
        n)))

(define (lc-fold-division n f)
  (let ((r (lc-folded (get n 4))))
    (if (and (lc-number? r) (= (get r 3) 0)) n (lc-fold-binary n f #f))))

(define (lc-fold-unary n f ints-only)
  (let ((x (lc-folded (get n 3))))
    (if (and (lc-number? x) (or (not ints-only) (lc-int? x)))
        (lc-rewrite n (f (get x 3)))
        n)))

; ---- tests ----

(define (lc-test e jump-if)
  (let ((t (get e 1)) (cmp (get LC-COMPARE (get e 1))))
    (cond (cmp (list (lc-compare e cmp jump-if)))
          ((= t "not") (lc-test (get e 3) (not jump-if)))
          ((= t "and") (lc-test-logic e #t jump-if))
          ((= t "or") (lc-test-logic e #f jump-if))
          ((or (= t "nil") (= t "false")) (if jump-if (list) (list (lc-jump))))
          ((or (= t "true") (lc-number? e) (= t "str")) (if jump-if (list (lc-jump)) (list)))
          (else (let ((m (lc-mark)) (r (lc-operand e)))
                  (lc-restore m)
                  (list (emit lc-p "Test" r 0 (if jump-if 0 1) 0)))))))

; `and` (all) or `or` as a test: the left operand decides the whole test or falls through to
; the right one.
(define (lc-test-logic e all jump-if)
  (if (= jump-if all)
      (let ((next (lc-test (get e 3) (not all))) (out (lc-test (get e 4) jump-if)))
        (lc-land next)
        out)
      (lc-append (lc-test (get e 3) jump-if) (lc-test (get e 4) jump-if))))

; A comparison: {register op, immediate-right op, immediate-left op, swapped, negated}.
(define (lc-comparison reg imm imm-left swap negate)
  (list (op-code reg) (op-code imm) (op-code imm-left) swap negate))

; The fused compare-and-jump of e, taken when e is jump-if.
(define (lc-compare e cmp jump-if)
  (let ((m (lc-mark)) (l (lc-folded (get e 3))) (rr (lc-folded (get e 4)))
        (flag (if (= jump-if (get cmp 5)) 1 0)) (eq (= (get cmp 1) LC-JEQ)) (pc nil))
    (set! pc
          (cond ((lc-imm? rr) (emit lc-p (get cmp 2) (lc-operand l) (get rr 3) flag 0))
                ((lc-imm? l) (emit lc-p (get cmp 3) (lc-operand rr) (get l 3) flag 0))
                ((and eq (lc-eq-constant? rr)) (emit lc-p "JeqK" (lc-operand l) (lc-eq-const rr) flag 0))
                ((and eq (lc-eq-constant? l)) (emit lc-p "JeqK" (lc-operand rr) (lc-eq-const l) flag 0))
                (else (let ((a (lc-operand l)) (b (lc-operand rr)))
                        (if (get cmp 4)
                            (emit lc-p (get cmp 1) b a flag 0)
                            (emit lc-p (get cmp 1) a b flag 0))))))
    (lc-restore m)
    pc))

(define (lc-constant? n) (or (lc-number? n) (= (get n 1) "str")))

; An operand == compares with as a constant: a number, a string, nil or a boolean.
(define (lc-eq-constant? n) (or (lc-constant? n) (= (get n 1) "nil") (= (get n 1) "true") (= (get n 1) "false")))
(define (lc-eq-const n)
  (cond ((lc-constant? n) (lc-value-const n))
        ((= (get n 1) "nil") (lc-const nil))
        (else (lc-const (= (get n 1) "true")))))

; A condition's value as a boolean in r.
(define (lc-boolean e r)
  (let ((no (lc-test e #f)))
    (emit lc-p "LoadBool" r 1 0 0)
    (let ((done (lc-jump)))
      (lc-land no)
      (emit lc-p "LoadBool" r 0 0 0)
      (lc-land (list done)))))

; `a and b` / `a or b` at base b: a's value stands unless it decides to go on to b.
(define (lc-logic-at e b)
  (lc-expr (get e 3) b)
  (let ((skip (emit lc-p "Test" b 0 (if (= (get e 1) "and") 1 0) 0)))
    (lc-expr (get e 4) b)
    (lc-land (list skip))))

; ---- values built at a base: calls, varargs, tables, concatenation ----

; A call or method call at base (the top temporary) with nres results (LC-OPEN: all, setting the
; top; LC-TAIL: a tail call). Leaves base + nres registers in use.
(define (lc-call-at e base nres)
  (let ((method (= (get e 1) "method")) (args nil) (nfixed 1))
    (if method
        (let ((obj (lc-operand (get e 3))))
          (lc-note (emit lc-p "SelfOp" base obj (lc-const (get e 4)) (lc-site)) LC-SLOT-OBJECT (lc-info (get e 3)))
          (lc-restore (+ base 1))
          (lc-temp)
          (set! args (get e 5))
          (set! nfixed 2))
        (do (lc-expr (get e 3) base)
            (set! args (get e 4))))
    (let ((open (lc-explist args LC-OPEN))
          (b (if open 0 (+ (lc-count args) nfixed))))
      (lc-note (if (= nres LC-TAIL) (emit lc-p "TailCall" base b 0 0) (emit lc-p "Call" base b (+ nres 1) 0))
               LC-SLOT-CALLEE
               (if method (list "method" (get e 4)) (lc-info (get e 3)))))
    (lc-set-top (+ base (lc-max0 nres)))))

(define (lc-vararg-at e base nres)
  (emit lc-p "VarArg" base 0 (+ nres 1) 0)
  (lc-set-top (+ base (lc-max0 nres))))

; A multi-valued expression at base, which must be the top temporary.
(define (lc-multi-at e base nres)
  (if (= (get e 1) "vararg") (lc-vararg-at e base nres) (lc-call-at e base nres)))

(define (lc-single-at e b) (lc-multi-at e b 1))

; The values of the list node lst into fresh registers from the first free one, adjusted to want
; values (LC-OPEN: all of them, the last expression setting the top). Whether it left them open.
(define (lc-explist lst want)
  (let ((n (lc-count lst)) (base (lc-mark)) (i 1) (open #f))
    (while (< i n)
      (lc-expr (get lst (+ i 2)) (lc-temp))
      (set! i (+ i 1)))
    (if (> n 0)
        (let ((e (get lst (+ n 2))))
          (if (lc-multi? e)
              (do (lc-multi-at e (lc-temp) (if (< want 0) LC-OPEN (lc-max0 (- want (- n 1)))))
                  (set! open (< want 0)))
              (lc-expr e (lc-temp)))))
    (if (>= want 0) (lc-adjust base want))
    open))

(define (lc-max0 x) (if (< x 0) 0 x))

; Exactly `want` values from base: nil for the missing ones, the extra ones dropped.
(define (lc-adjust base want)
  (let ((have (- (lc-mark) base)))
    (if (< have want)
        (let ((r (lc-reserve (- want have))))
          (emit lc-p "LoadNil" r (- (- want have) 1) 0 0)))
    (lc-restore (+ base want))))

(define (lc-table-at e b)
  (let ((items (get e 3)) (fields (get e 4)) (i 1))
    (emit lc-p "NewTable" b (lc-count items) (lc-count fields) 0)
    (while (<= i (lc-count fields))
      (lc-field b (get fields (+ i 2)))
      (set! i (+ i 1)))
    (lc-items b items)))

(define (lc-field b f)
  (let ((m (lc-mark)) (key (lc-folded (get f 3))) (v (get f 4)))
    (cond ((= (get key 1) "str") (emit lc-p "SetField" b (lc-value-const key) (lc-operand v) (lc-site)))
          ((lc-imm? key) (emit lc-p "SetIndexI" b (get key 3) (lc-operand v) 0))
          (else (let ((k (lc-operand key)))
                  (emit lc-p "SetIndex" b k (lc-operand v) 0))))
    (lc-restore m)))

; The positional items, stored by SetList every LC-FLUSH of them; an open last item stores up
; to the top.
(define (lc-items b items)
  (let ((n (lc-count items)) (i 1) (pending 0) (stored 0))
    (while (<= i n)
      (let ((e (get items (+ i 2))))
        (if (and (= i n) (lc-multi? e))
            (do (lc-multi-at e (lc-temp) LC-OPEN)
                (emit lc-p "SetList" b 0 stored 0)
                (set! pending 0))
            (do (lc-expr e (lc-temp))
                (set! pending (+ pending 1)))))
      (if (or (= pending LC-FLUSH) (and (= i n) (> pending 0)))
          (do (emit lc-p "SetList" b pending stored 0)
              (set! stored (+ stored pending))
              (set! pending 0)
              (lc-restore (+ b 1))))
      (set! i (+ i 1)))
    (lc-restore (+ b 1))))

; `a .. b .. c` (right-nested) at base b: every operand in consecutive registers, one Concat.
(define (lc-concat-at e b)
  (let ((x e) (last b))
    (lc-expr (get x 3) b)
    (while (= (get (get x 4) 1) "..")
      (set! x (get x 4))
      (set! last (lc-temp))
      (lc-expr (get x 3) last))
    (set! last (lc-temp))
    (lc-expr (get x 4) last)
    (emit lc-p "Concat" b b last 0)
    (lc-restore (+ b 1))))

; ---- the expression table ----

(define LC-EXPR (table))
(define LC-FOLD (table))
(define LC-COMPARE (table))
(define LC-JEQ (op-code "Jeq"))
(put! LC-COMPARE "==" (lc-comparison "Jeq" "JeqI" "JeqI" #f #f))
(put! LC-COMPARE "~=" (lc-comparison "Jeq" "JeqI" "JeqI" #f #t))
(put! LC-COMPARE "<" (lc-comparison "Jlt" "JltI" "JgtI" #f #f))
(put! LC-COMPARE "<=" (lc-comparison "Jle" "JleI" "JgeI" #f #f))
(put! LC-COMPARE ">" (lc-comparison "Jlt" "JgtI" "JltI" #t #f))
(put! LC-COMPARE ">=" (lc-comparison "Jle" "JgeI" "JleI" #t #f))

(define (lc-ops pairs)
  (let ((t (table)) (i 1))
    (while (< i (len pairs))
      (put! t (get pairs i) (op-code (get pairs (+ i 1))))
      (set! i (+ i 2)))
    t))
(define LC-BINARY (lc-ops '("+" "Add" "-" "Sub" "*" "Mul" "/" "Div" "//" "IDiv" "%" "Mod" "^" "Pow"
                            "&" "BAnd" "|" "BOr" "~" "BXor" "<<" "Shl" ">>" "Shr")))
(define LC-UNARY (lc-ops '("neg" "Unm" "bnot" "BNot" "not" "Not" "len" "Len")))
(define LC-WITH-K (lc-ops '("+" "AddK" "-" "SubK" "*" "MulK" "%" "ModK")))

(put! LC-FOLD "+" (fn (n) (lc-fold-binary n (fn (a b) (+ a b)) #f)))
(put! LC-FOLD "-" (fn (n) (lc-fold-binary n (fn (a b) (- a b)) #f)))
(put! LC-FOLD "*" (fn (n) (lc-fold-binary n (fn (a b) (* a b)) #f)))
(put! LC-FOLD "^" (fn (n) (lc-fold-binary n (fn (a b) (^ a b)) #f)))
(put! LC-FOLD "/" (fn (n) (lc-fold-division n (fn (a b) (/ a b)))))
(put! LC-FOLD "//" (fn (n) (lc-fold-division n (fn (a b) (// a b)))))
(put! LC-FOLD "%" (fn (n) (lc-fold-division n (fn (a b) (% a b)))))
(put! LC-FOLD "&" (fn (n) (lc-fold-binary n (fn (a b) (& a b)) #t)))
(put! LC-FOLD "|" (fn (n) (lc-fold-binary n (fn (a b) (| a b)) #t)))
(put! LC-FOLD "~" (fn (n) (lc-fold-binary n (fn (a b) (~ a b)) #t)))
(put! LC-FOLD "<<" (fn (n) (lc-fold-binary n (fn (a b) (<< a b)) #t)))
(put! LC-FOLD ">>" (fn (n) (lc-fold-binary n (fn (a b) (>> a b)) #t)))
(put! LC-FOLD "neg" (fn (n) (lc-fold-unary n (fn (a) (- a)) #f)))
(put! LC-FOLD "bnot" (fn (n) (lc-fold-unary n (fn (a) (~ a)) #t)))

(put! LC-EXPR "nil" (fn (e r) (emit lc-p "LoadNil" r 0 0 0)))
(put! LC-EXPR "true" (fn (e r) (emit lc-p "LoadBool" r 1 0 0)))
(put! LC-EXPR "false" (fn (e r) (emit lc-p "LoadBool" r 0 0 0)))
(put! LC-EXPR "int" lc-int)
(put! LC-EXPR "float" lc-k)
(put! LC-EXPR "str" lc-k)
(put! LC-EXPR "name" lc-name)
(put! LC-EXPR "index" lc-index)
(put! LC-EXPR "paren" (fn (e r) (lc-expr (get e 3) r)))
(put! LC-EXPR "func" (fn (e r) (emit lc-p "Closure" r (child lc-p (lc-function e)) 0 0)))
(put! LC-EXPR "call" (fn (e r) (lc-at e r lc-single-at)))
(put! LC-EXPR "method" (fn (e r) (lc-at e r lc-single-at)))
(put! LC-EXPR "vararg" (fn (e r) (lc-at e r lc-single-at)))
(put! LC-EXPR "table" (fn (e r) (lc-at e r lc-table-at)))
(put! LC-EXPR ".." (fn (e r) (lc-at e r lc-concat-at)))
(put! LC-EXPR "and" (fn (e r) (lc-at e r lc-logic-at)))
(put! LC-EXPR "or" (fn (e r) (lc-at e r lc-logic-at)))
(put! LC-EXPR "not" lc-unary)
(put! LC-EXPR "len" lc-unary)
(put! LC-EXPR "neg" lc-unary)
(put! LC-EXPR "bnot" lc-unary)
(let ((ops '("+" "-" "*" "/" "//" "%" "^" "&" "|" "~" "<<" ">>")) (i 1))
  (while (<= i (len ops))
    (put! LC-EXPR (get ops i) lc-arith)
    (set! i (+ i 1))))
(let ((ops '("==" "~=" "<" "<=" ">" ">=")) (i 1))
  (while (<= i (len ops))
    (put! LC-EXPR (get ops i) lc-boolean)
    (set! i (+ i 1))))
