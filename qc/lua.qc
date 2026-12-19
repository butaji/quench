;; legacy: mutates
; lua.qc: Lua statements, functions and the entry point (after lua-scope.qc and lua-expr.qc).
; Loading the three evaluates to `lua-compile`.

; ---- blocks ----

(define (lc-block b)
  (lc-enter-block #f)
  (lc-statements b)
  (lc-leave-block))

(define (lc-statements b)
  (let ((n (lc-count b)) (i 1))
    (while (<= i n)
      (let ((s (get b (+ i 2))))
        (lc-set-line s)
        (if (= (get s 1) "label")
            (lc-label (get s 3) (get s 2) (lc-only-labels-after b i n))
            ((get LC-STAT (get s 1)) s)))
      (lc-restore (lc-level (get lc-f LC-F-NVARS)))
      (set! i (+ i 1)))))

; Whether only labels follow statement i of block b: a label there is past every local's scope.
(define (lc-only-labels-after b i n)
  (let ((j (+ i 1)) (only #t))
    (while (and only (<= j n))
      (if (not (= (get (get b (+ j 2)) 1) "label")) (set! only #f))
      (set! j (+ j 1)))
    only))

; ---- functions ----

; A func node {func, line, names, vararg, block, name} compiled: a finished prototype handle.
(define (lc-function e)
  (let ((params (get e 3)) (i 1))
    (lc-open-func (get e 6) (lc-count params) (get e 4) (get lc-f LC-F-CHUNK))
    (lc-enter-block #f)
    (while (<= i (lc-count params))
      (lc-declare (get params (+ i 2)) (lc-temp) nil)
      (set! i (+ i 1)))
    (lc-statements (get e 5))
    (emit lc-p "Return0" 0 0 0 0)
    (lc-leave-block)
    (lc-close-func)))

; ---- locals and assignment ----

(define (lc-local s)
  (let ((names (get s 3)) (n (lc-count (get s 3))) (base (lc-mark)) (i 1))
    (lc-explist (get s 4) n)
    (while (<= i n)
      (let ((x (get names (+ i 2))))
        (if (= (kind x) "string")
            (lc-declare x (+ base (- i 1)) nil)
            (do (if (= (get x 4) "close") (lc-error (get s 2) "<close> variables are not supported"))
                (lc-declare (get x 3) (+ base (- i 1)) (get x 4)))))
      (set! i (+ i 1)))))

(define (lc-local-function s)
  (let ((r (lc-temp)))
    (lc-declare (get s 3) r nil)
    (emit lc-p "Closure" r (child lc-p (lc-function (get s 4))) 0 0)))

(define (lc-check-const name line v)
  (let ((var (lc-var-named name v)))
    (if (and var (get var LC-V-ATTR))
        (lc-error line (.. "attempt to assign to const variable '" name "'")))))

; Stores e into a name or index target, evaluating the target's parts first.
(define (lc-store-expr t e)
  (if (= (get t 1) "name")
      (let ((name (get t 3)) (v (lc-resolve (get t 3))))
        (lc-check-const name (get t 2) v)
        (if (lc-local? v)
            (lc-expr e v)
            (lc-store-name v name (lc-operand e))))
      (let ((obj (lc-operand (get t 3))) (key (lc-key (get t 4))))
        (lc-note (lc-store-index obj key (lc-operand e)) LC-SLOT-OBJECT (lc-info (get t 3))))))

(define (lc-store-name v name src)
  (cond ((= v LC-GLOBAL) (emit lc-p "SetGlobal" src (lc-const name) 0 (lc-site)))
        ((lc-local? v) (if (not (= v src)) (emit lc-p "Move" v src 0 0)))
        (else (emit lc-p "SetUpval" src (- v LC-UPVAL) 0 0))))

; An index target's key: a field-name string, an immediate integer node, or a register.
(define (lc-key k)
  (let ((f (lc-folded k)))
    (if (or (= (get f 1) "str") (lc-imm? f)) f (lc-operand f))))

(define (lc-store-index obj key src)
  (cond ((= (kind key) "int") (emit lc-p "SetIndex" obj key src 0))
        ((= (get key 1) "str") (emit lc-p "SetField" obj (lc-const (get key 3)) src (lc-site)))
        (else (emit lc-p "SetIndexI" obj (get key 3) src 0))))

(define (lc-assign s)
  (let ((targets (get s 3)) (exprs (get s 4)))
    (if (and (= (lc-count targets) 1) (= (lc-count exprs) 1))
        (lc-store-expr (get targets 3) (get exprs 3))
        (lc-assign-many targets exprs))))

; Every target's table and key into fresh registers (so an assignment cannot change them), then
; the values, then the stores, last to first.
(define (lc-assign-many targets exprs)
  (let ((n (lc-count targets)) (parts (table)) (i 1) (base 0))
    (while (<= i n)
      (put! parts i (lc-target-parts (get targets (+ i 2))))
      (set! i (+ i 1)))
    (set! base (lc-mark))
    (lc-explist exprs n)
    (while (> i 1)
      (set! i (- i 1))
      (lc-store-parts (get targets (+ i 2)) (get parts i) (+ base (- i 1))))))

(define (lc-copy e)
  (let ((r (lc-temp)))
    (lc-expr e r)
    r))

(define (lc-target-parts t)
  (if (= (get t 1) "name")
      (let ((v (lc-resolve (get t 3))))
        (lc-check-const (get t 3) (get t 2) v)
        v)
      (let ((obj (lc-copy (get t 3))) (k (lc-folded (get t 4))))
        (list obj (if (or (= (get k 1) "str") (lc-imm? k)) k (lc-copy k))))))

(define (lc-store-parts t parts src)
  (if (= (get t 1) "name")
      (lc-store-name parts (get t 3) src)
      (lc-store-index (get parts 1) (get parts 2) src)))

; `function a.b:c () end`: the closure, stored to its target.
(define (lc-function-stat s)
  (let ((r (lc-temp)) (t (get s 3)))
    (emit lc-p "Closure" r (child lc-p (lc-function (get s 4))) 0 0)
    (if (= (get t 1) "name")
        (let ((v (lc-resolve (get t 3))))
          (lc-check-const (get t 3) (get t 2) v)
          (lc-store-name v (get t 3) r))
        (let ((obj (lc-operand (get t 3))) (key (lc-key (get t 4))))
          (lc-store-index obj key r)))))

; ---- control ----

(define (lc-if s)
  (let ((n (lc-count s)) (i 1) (exits (list)))
    (while (< i n)
      (let ((no (lc-test (lc-kid s i) #f)))
        (lc-block (lc-kid s (+ i 1)))
        (if (< (+ i 1) n) (lc-push exits (lc-jump)))
        (lc-land no))
      (set! i (+ i 2)))
    (if (= i n) (lc-block (lc-kid s n)))
    (lc-land exits)))

(define (lc-while s)
  (let ((start (lc-pc)) (no (lc-test (get s 3) #f)))
    (lc-enter-block #t)
    (lc-block (get s 4))
    (lc-patch (lc-jump) start)
    (lc-leave-block)
    (lc-land no)))

(define (lc-repeat s)
  (let ((start (lc-pc)))
    (lc-enter-block #t)
    (lc-enter-block #f)
    (lc-statements (get s 3))
    (let ((no (lc-test (get s 4) #f)) (b (get lc-f LC-F-BL)))
      (if (lc-block-captured b)
          (let ((exit (lc-jump)))
            (lc-land no)
            (emit lc-p "Close" (lc-level (get b LC-B-NVARS)) 0 0 0)
            (set! no (list (lc-jump)))
            (lc-land (list exit))))
      (lc-patch-all no start))
    (lc-leave-block)
    (lc-leave-block)))

; Declares n hidden locals (the loop's state) at base: named so no Lua name can see them.
(define (lc-hidden base n)
  (let ((i 0))
    (while (< i n)
      (lc-declare "(for state)" (+ base i) nil)
      (set! i (+ i 1)))))

; `for v = start, limit, step do body end` {fornum, line, v, start, limit, step|nil, block}.
(define (lc-fornum s)
  (let ((base (lc-mark)))
    (lc-enter-block #t)
    (lc-expr (get s 4) (lc-temp))
    (lc-expr (get s 5) (lc-temp))
    (if (get s 6) (lc-expr (get s 6) (lc-temp)) (emit lc-p "LoadI" (lc-temp) 1 0 0))
    (lc-hidden base 3)
    (let ((prep (emit lc-p "ForPrep" base 0 0 0)))
      (lc-enter-block #f)
      (lc-declare (get s 3) (lc-temp) nil)
      (lc-statements (get s 7))
      (lc-leave-block)
      (let ((back (emit lc-p "ForLoop" base 0 0 0)))
        (lc-patch back (+ prep 1))
        (lc-patch prep (+ back 1))))
    (lc-leave-block)))

; The generic for's hidden state: iterator, state, control, closing value.
(define LC-TFOR-STATE 4)

(define (lc-forin s)
  (let ((base (lc-mark)) (names (get s 3)) (n (lc-count (get s 3))) (i 1))
    (lc-enter-block #t)
    (lc-explist (get s 4) LC-TFOR-STATE)
    (lc-hidden base LC-TFOR-STATE)
    (let ((prep (emit lc-p "TForPrep" base 0 0 0)))
      (lc-enter-block #f)
      (while (<= i n)
        (lc-declare (get names (+ i 2)) (lc-temp) nil)
        (set! i (+ i 1)))
      (lc-statements (get s 5))
      (lc-leave-block)
      (lc-patch prep (lc-pc))
      (emit lc-p "TForCall" base 0 n 0)
      (lc-patch (emit lc-p "TForLoop" base 0 0 0) (+ prep 1)))
    (lc-leave-block)))

(define (lc-return s)
  (let ((exprs (get s 3)) (n (lc-count (get s 3))) (m (lc-mark)))
    (cond ((= n 0) (emit lc-p "Return0" 0 0 0 0))
          ((and (= n 1) (or (= (get (get exprs 3) 1) "call") (= (get (get exprs 3) 1) "method")))
           (lc-call-at (get exprs 3) (lc-temp) LC-TAIL))
          ((and (= n 1) (not (lc-multi? (get exprs 3))))
           (emit lc-p "Return1" (lc-operand (get exprs 3)) 0 0 0))
          (else (let ((open (lc-explist exprs LC-OPEN)))
                  (emit lc-p "Return" m (if open 0 (+ n 1)) 0 0))))
    (lc-restore m)))

; ---- the statement table and the entry point ----

(define LC-STAT (table))
(put! LC-STAT "local" lc-local)
(put! LC-STAT "localfunc" lc-local-function)
(put! LC-STAT "assign" lc-assign)
(put! LC-STAT "callstat" (fn (s) (lc-call-at (get s 3) (lc-temp) 0)))
(put! LC-STAT "function" lc-function-stat)
(put! LC-STAT "if" lc-if)
(put! LC-STAT "while" lc-while)
(put! LC-STAT "repeat" lc-repeat)
(put! LC-STAT "fornum" lc-fornum)
(put! LC-STAT "forin" lc-forin)
(put! LC-STAT "do" (fn (s) (lc-block (get s 3))))
(put! LC-STAT "return" lc-return)
(put! LC-STAT "break" (fn (s) (lc-goto "break" (get s 2))))
(put! LC-STAT "goto" (fn (s) (lc-goto (get s 3) (get s 2))))

; Compiles a chunk node {chunk, line, block}: a prototype handle for `proto-load`.
(define (lua-compile chunk chunkname)
  (set! lc-f #f)
  (set! lc-p nil)
  (lc-open-func "main chunk" 0 #t chunkname)
  (lc-enter-block #f)
  (lc-statements (get chunk 3))
  (emit lc-p "Return0" 0 0 0 0)
  (lc-leave-block)
  (lc-close-func))

lua-compile
