; qc-emit.qc: the QuenchCode compiler written in QuenchCode. `(qe-compile forms name)` takes the
; expanded core forms of a chunk (a Block node of forms, as `expand_all` leaves them) to the
; prototype the chunk compiles to, through the compiler primitives (proto-new, emit, const, child,
; upval, note, set-line, patch-d, patch-a, finish, op-code). It returns the prototype's handle.
;
; Registers are allocated as Lua's compiler does: locals at the bottom of the frame in declaration
; order, temporaries above them, released in stack order. Every expression is compiled for a
; destination (a register, nowhere, or the function's return), and the ops, constants, sites,
; jumps and debug notes are the same for every chunk the compiler accepts. A destination is an
; integer: a register (0..255), QE-EFFECT or QE-TAIL. A form's arguments are a table, item 1 the first argument.
;
; Every global here starts with qe- so no program can name (and clobber) one.

; ---- constants ----

(define QE-UPVAL 256)
(define QE-GLOBAL -1)
(define QE-EFFECT -1)
(define QE-TAIL -2)
(define QE-MAX-REGS 255)
(define QE-IMM-MIN -32768)
(define QE-IMM-MAX 32767)
; Items stored per SetList (LFIELDS_PER_FLUSH), and a call's results: all of them, one, none.
(define QE-FLUSH 50)
(define QE-ALL 0)
(define QE-NO-RESULTS 1)
(define QE-ONE-RESULT 2)
; The registers of a numeric for below its variable (index, count, step), and of a generic for
; (iterator, state, control, closing value) below its variables.
(define QE-FOR-STATE 3)
(define QE-FORIN-STATE 4)
(define QE-FORIN-CLOSING 3)
; The operand slots of a note (object, second, callee: `slot` in src/proto.rs).
(define QE-OBJECT 0)
(define QE-SECOND 1)
(define QE-CALLEE 2)
; The symbol nil, as a form.
(define QE-NIL "nil")

; A function being compiled: its prototype, enclosing function, locals and their count, upvalue
; names and their count, free register, frame size, sites, loops, labels, gotos, the name it is
; the one value of, its arity, vararg flag and current source line.
(define QE-F-P 1)
(define QE-F-OUTER 2)
(define QE-F-VARS 3)
(define QE-F-NVARS 4)
(define QE-F-UPNAMES 5)
(define QE-F-NUP 6)
(define QE-F-FREE 7)
(define QE-F-REGS 8)
(define QE-F-SITES 9)
(define QE-F-LOOPS 10)
(define QE-F-NLOOPS 11)
(define QE-F-LABELS 12)
(define QE-F-NLABELS 13)
(define QE-F-GOTOS 14)
(define QE-F-NGOTOS 15)
(define QE-F-ME 16)
(define QE-F-ARITY 17)
(define QE-F-VARARG 18)
(define QE-F-LINE 19)
; A local: its name, register, whether a nested function captured it, and whether it is another
; name for an enclosing local's register.
(define QE-V-NAME 1)
(define QE-V-REG 2)
(define QE-V-CAPTURED 3)
(define QE-V-ALIAS 4)
; A loop: where break lands (its first register) and its break jumps.
(define QE-L-BASE 1)
(define QE-L-BREAKS 2)
; A label: name, pc, register level and locals in scope.
(define QE-LB-NAME 1)
(define QE-LB-PC 2)
(define QE-LB-LEVEL 3)
(define QE-LB-NVARS 4)
; A goto waiting for its label: name, jump, the Close before it (or #f), register level.
(define QE-G-NAME 1)
(define QE-G-JMP 2)
(define QE-G-CLOSE 3)
(define QE-G-LEVEL 4)

; ---- the chunk being compiled ----

; The current function (a record above) and the source name, whether the chunk has source lines
; (its notes), the binding counts of its names, the shadowing count of each name a binding has
; (`is_bound`), and the name the next lambda is the one value of (`pending_me`).
(define QE-F #f)
(define QE-SOURCE "")
(define QE-DEBUG #f)
(define QE-BOUND (table))
(define QE-SHADOW (table))
(define QE-PENDING-ME #f)

; The current prototype handle.
(define (qe-p) (get QE-F QE-F-P))
(define (qe-emit op a b c d) (emit (qe-p) op a b c d))
(define (qe-emit-pc op a b c d) (emit (qe-p) op a b c d))
(define (qe-pc) (proto-pc (qe-p)))
(define (qe-const v) (const (qe-p) v))
(define (qe-jump) (qe-emit-pc (op-code "Jmp") 0 0 0 0))
(define (qe-patch-to pc target) (patch-d (qe-p) pc (- target (+ pc 1))))
(define (qe-land js) (qe-patch-all js (qe-pc)))
(define (qe-patch-all js target)
  (let ((i 1))
    (while (<= i (len js))
      (qe-patch-to (get js i) target)
      (set! i (+ i 1)))))
(define (qe-push js pc) (put! js (+ (len js) 1) pc) js)
(define (qe-append out js)
  (let ((i 1))
    (while (<= i (len js))
      (qe-push out (get js i))
      (set! i (+ i 1)))
    out))

; ---- forms: the node of a form, its head and arguments ----

(define (qe-node? x) (= (kind x) "table"))
(define (qe-sym? x) (= (kind x) "string"))
(define (qe-int? x) (= (kind x) "int"))
(define (qe-number? x) (or (= (kind x) "int") (= (kind x) "float")))
(define (qe-nil-sym? x) (and (qe-sym? x) (= x QE-NIL)))
(define (qe-head? x name) (and (qe-node? x) (= (get x 1) name)))
(define (qe-imm? x) (and (qe-int? x) (>= x QE-IMM-MIN) (<= x QE-IMM-MAX)))
; The items of x from i to the last (x a node or a table).
(define (qe-from x i) (qe-range x i (len x)))
; The items of x from i to j.
(define (qe-range x i j) (slice x i j))
; Whether a form is (quote x).
(define (qe-quote? x) (and (qe-head? x "quote") (= (len x) 2)))
; The string a form quotes (`'s`, `"s"`), or #f.
(define (qe-string-literal x)
  (and (qe-quote? x) (qe-sym? (get x 2)) (get x 2)))
; The datum of quote form q: the nil symbol a residual quotes is nil; a string literal is a string.
(define (qe-quoted-datum q)
  (let ((x (get q 2)))
    (if (and (= x QE-NIL) (not (quoted-str? q))) nil x)))
; A bare item's datum: the symbol nil is nil.
(define (qe-datum t) (if (= t QE-NIL) nil t))
(define (qe-literal t)
  (qe-const (if (qe-quote? t) (qe-quoted-datum t) (qe-datum t))))
; `(at LINE e)`, unshadowed.
(define (qe-at-form? e)
  (and (qe-head? e "at") (= (len e) 3) (qe-int? (get e 2)) (not (qe-bound? "at"))))
(define (qe-varargs-form? e) (and (qe-head? e "...") (= (len e) 1)))

; ---- names ----

(define (qe-bound? h) (let ((c (get QE-SHADOW h))) (and c (> c 0))))
(define (qe-bound-of x) (and (qe-sym? x) (get QE-BOUND x)))
(define (qe-enter name) (put! QE-SHADOW name (+ (or (get QE-SHADOW name) 0) 1)))
(define (qe-leave name) (put! QE-SHADOW name (- (get QE-SHADOW name) 1)))

; ---- the function being compiled ----

(define (qe-new-func p outer me arity vararg)
  (list p outer (table) 0 (table) 0 0 0 0 (table) 0 (table) 0 (table) 0 me arity vararg 0))

; Compiles a nested function `name` of `params` (names; vararg when the last is `...` was
; stripped) with `body` (a table of forms), and returns its prototype handle.
(define (qe-function name params vararg body)
  (let ((p (proto-new name (len params) vararg QE-SOURCE)) (me QE-PENDING-ME) (i 1) (f nil))
    (set! QE-PENDING-ME #f)
    (set! f (qe-new-func p QE-F me (len params) vararg))
    (set! QE-F f)
    (while (<= i (len params))
      (qe-declare (get params i) (qe-temp))
      (set! i (+ i 1)))
    (qe-body body QE-TAIL)
    (qe-check-gotos)
    (qe-leave-func f)
    (finish p (get f QE-F-REGS) (get f QE-F-SITES))
    (set! QE-F (get f QE-F-OUTER))
    p))

; The function f's names leave scope.
(define (qe-leave-func f)
  (let ((i 1))
    (while (<= i (get f QE-F-NVARS))
      (qe-leave (get (get (get f QE-F-VARS) i) QE-V-NAME))
      (set! i (+ i 1)))
    (set! i 1)
    (while (<= i (get f QE-F-NUP))
      (qe-leave (get (get f QE-F-UPNAMES) i))
      (set! i (+ i 1)))))

(define (qe-check-gotos)
  (if (> (get QE-F QE-F-NGOTOS) 0)
      (fail (.. "qc: no visible label '" (get (get (get QE-F QE-F-GOTOS) 1) QE-G-NAME) "' for <goto>"))))

; Registers: temporaries are allocated from the first free register, released in stack order.
(define (qe-reserve n)
  (let ((r (get QE-F QE-F-FREE)) (top 0))
    (set! top (+ r n))
    (if (> top QE-MAX-REGS) (fail "qc: function or expression needs too many registers"))
    (if (> top (get QE-F QE-F-REGS)) (put! QE-F QE-F-REGS top))
    (put! QE-F QE-F-FREE top)
    r))
(define (qe-temp) (qe-reserve 1))
(define (qe-mark) (get QE-F QE-F-FREE))
(define (qe-restore m) (put! QE-F QE-F-FREE m))

(define (qe-declare name reg) (qe-push-local name reg #f))
(define (qe-push-local name reg alias)
  (qe-enter name)
  (let ((n (+ (get QE-F QE-F-NVARS) 1)))
    (put! (get QE-F QE-F-VARS) n (list name reg #f alias))
    (put! QE-F QE-F-NVARS n)))

; The locals of the current function, from the first past `kept`, removed (returned, in order).
(define (qe-drain kept)
  (let ((gone (table)) (i (+ kept 1)) (n (get QE-F QE-F-NVARS)) (k 1))
    (while (<= i n)
      (put! gone k (get (get QE-F QE-F-VARS) i))
      (set! k (+ k 1))
      (set! i (+ i 1)))
    (put! QE-F QE-F-NVARS kept)
    gone))

; The register level of the first n locals: the next register after them.
; Leaves a scope: drops the locals past `kept`, frees their registers and closes the upvalues a
; nested function captured, unless the destination is the function's return.
(define (qe-end-scope kept m dst)
  (let ((gone nil) (low #f) (i 1))
    (qe-drop-labels (get QE-F QE-F-NLABELS) kept)
    (set! gone (qe-drain kept))
    (while (<= i (len gone))
      (let ((l (get gone i)))
        (qe-leave (get l QE-V-NAME))
        (if (and (get l QE-V-ALIAS) (get l QE-V-CAPTURED)) (qe-mark-owner (get l QE-V-REG))))
      (set! i (+ i 1)))
    (set! i 1)
    (while (<= i (len gone))
      (let ((l (get gone i)))
        (if (and (not (get l QE-V-ALIAS)) (get l QE-V-CAPTURED) (or (not low) (< (get l QE-V-REG) low)))
            (set! low (get l QE-V-REG))))
      (set! i (+ i 1)))
    (if (and low (not (= dst QE-TAIL))) (qe-emit (op-code "Close") low 0 0 0))
    (qe-restore m)))

; The owner of an alias register: the last local of that register that is not an alias is captured.
(define (qe-mark-owner reg)
  (let ((i (get QE-F QE-F-NVARS)) (done #f))
    (while (and (> i 0) (not done))
      (let ((o (get (get QE-F QE-F-VARS) i)))
        (if (and (= (get o QE-V-REG) reg) (not (get o QE-V-ALIAS)))
            (do (put! o QE-V-CAPTURED #t) (set! done #t))))
      (set! i (- i 1)))))

; Whether a local of the current function from register `level` up is captured.
(define (qe-captured-from level)
  (let ((i 1) (hit #f))
    (while (and (<= i (get QE-F QE-F-NVARS)) (not hit))
      (let ((l (get (get QE-F QE-F-VARS) i)))
        (if (and (get l QE-V-CAPTURED) (>= (get l QE-V-REG) level)) (set! hit #t)))
      (set! i (+ i 1)))
    hit))

; `name` at nesting level f: a local, an upvalue, or an upvalue of an enclosing function's local.
; `inner`: f is enclosed by the function the name is compiled in.
(define (qe-local-of f name)
  (let ((i (get f QE-F-NVARS)) (hit #f))
    (while (and (> i 0) (not hit))
      (if (= (get (get (get f QE-F-VARS) i) QE-V-NAME) name) (set! hit (get (get f QE-F-VARS) i)))
      (set! i (- i 1)))
    hit))
(define (qe-up-index f name)
  (let ((i 1) (hit #f))
    (while (and (<= i (get f QE-F-NUP)) (not hit))
      (if (= (get (get f QE-F-UPNAMES) i) name) (set! hit i))
      (set! i (+ i 1)))
    (if hit (- hit 1) #f)))
(define (qe-find f name inner)
  (let ((hit (qe-local-of f name)) (ui (qe-up-index f name)) (outer (get f QE-F-OUTER)))
    (cond (hit (if inner (put! hit QE-V-CAPTURED #t)) (get hit QE-V-REG))
          (ui (+ QE-UPVAL ui))
          ((not outer) QE-GLOBAL)
          (else (let ((v (qe-find outer name #t)))
                  (cond ((= v QE-GLOBAL) QE-GLOBAL)
                        ((< v QE-UPVAL) (qe-capture f name #t v))
                        (else (qe-capture f name #f (- v QE-UPVAL)))))))))
(define (qe-capture f name in-stack index)
  (qe-enter name)
  (let ((i (upval (get f QE-F-P) in-stack index)))
    (put! (get f QE-F-UPNAMES) (+ i 1) name)
    (put! f QE-F-NUP (+ i 1))
    (+ QE-UPVAL i)))
(define (qe-resolve name) (qe-find QE-F name #f))
(define (qe-local? v) (and (>= v 0) (< v QE-UPVAL)))

; ---- sites, constants, globals ----

(define (qe-site)
  (let ((s (get QE-F QE-F-SITES)))
    (put! QE-F QE-F-SITES (+ s 1))
    s))
(define (qe-global op r name)
  (let ((k (qe-const name)) (site (qe-site)))
    (qe-emit op r k 0 site)))

; ---- debug notes: what an error names for an operand (as notes.rs) ----

(define (qe-info e)
  (let ((s (qe-var-name e)))
    (cond (s (let ((v (qe-resolve s)))
               (list (cond ((qe-local? v) "local") ((= v QE-GLOBAL) "global") (else "upvalue"))
                     (source-name s))))
          ((and (qe-head? e "get") (= (len e) 3) (not (qe-bound? "get")) (qe-string-literal (get e 3)))
           (list "field" (qe-string-literal (get e 3))))
          (else #f))))
(define (qe-note pc slot e)
  (if QE-DEBUG
      (let ((info (qe-info e)))
        (if info (note (qe-p) pc slot (get info 1) (get info 2))))))
(define (qe-note-operands object second)
  (let ((pc (- (qe-pc) 1)))
    (qe-note pc QE-OBJECT object)
    (if second (qe-note pc QE-SECOND second))))
(define (qe-note-method pc name)
  (if QE-DEBUG (note (qe-p) pc QE-CALLEE "method" name)))

; The lines: `(at LINE e)` sets its instructions' line; the line before is restored after it.
(define (qe-set-line n)
  (put! QE-F QE-F-LINE n)
  (set-line (qe-p) n))
(define (qe-at-line line f)
  (if (not (qe-int? line)) (fail "qc: (at line e) needs a constant line"))
  (let ((before (get QE-F QE-F-LINE)))
    (qe-set-line line)
    (let ((r (f)))
      (qe-set-line before)
      r)))

; ---- values: a destination, a base, delivering a value ----

; A value built into dst: qe-into gives the register it is built in (dst, or a temporary), and
; qe-done delivers it to a tail and frees the temporary. No closure: a value's builder is inline.
(define (qe-into dst) (if (>= dst 0) dst (qe-temp)))
(define (qe-done dst r)
  (if (< dst 0)
      (do (if (= dst QE-TAIL) (qe-emit (op-code "Return1") r 0 0 0))
          (qe-restore r))))
; One op building a value into dst: its destination first, then its operands.
(define (qe-op-into dst op a b c)
  (let ((r (qe-into dst)))
    (qe-emit op r a b c)
    (qe-done dst r)))

; The base for a value built above it: dst itself when it is the top temporary, else a fresh one.
(define (qe-base dst)
  (if (and (>= dst 0) (= (+ dst 1) (qe-mark))) dst (qe-temp)))

; Moves the value built at base to dst.
(define (qe-deliver base dst)
  (cond ((and (>= dst 0) (not (= dst base))) (qe-emit (op-code "Move") dst base 0 0))
        ((= dst QE-TAIL) (qe-emit (op-code "Return1") base 0 0 0))
        (else nil)))

(define (qe-nil dst)
  (if (not (= dst QE-EFFECT))
      (qe-op-into dst (op-code "LoadNil") 0 0 0)))

; A sequence: every form for its effect but the last, which goes to dst.
(define (qe-body forms dst)
  (let ((n (len forms)) (i 1))
    (if (= n 0)
        (qe-nil dst)
        (do (while (< i n)
              (qe-expr (get forms i) QE-EFFECT)
              (set! i (+ i 1)))
            (qe-expr (get forms n) dst)))))

; ---- expressions ----

(define (qe-expr e dst)
  (cond ((qe-node? e)
         (if (= (len e) 0) (fail "qc: () is not an expression") (qe-form e dst)))
        ((= dst QE-EFFECT) nil)
        ((and (qe-sym? e) (not (qe-nil-sym? e))) (qe-variable e dst))
        (else (let ((r (qe-into dst)))
                (qe-atom e r)
                (qe-done dst r)))))

; A form's items from index 2 are its arguments: specials get them as a list, operators and calls
; read them in place (from = the index of the first argument, n = how many there are).
(define (qe-form x dst)
  (let ((head (get x 1)))
    (if (and (qe-sym? head) (not (qe-bound? head)))
        (let ((f (get QE-SPECIAL head)))
          (cond (f (do (f x (qe-from x 2) dst) nil))
                ((qe-operator head x 2 dst) nil)
                (else (qe-call head x 2 dst))))
        (qe-call head x 2 dst))))

; The argument count of x from index from, and its i-th (1-based) argument.
(define (qe-nargs x from) (+ (- (len x) from) 1))
(define (qe-nth x from i) (get x (- (+ from i) 1)))

; A constant (or the nil symbol) into r: an immediate, a boolean, nil, or a constant.
(define (qe-atom t r)
  (if (qe-nil-sym? t) (qe-emit (op-code "LoadNil") r 0 0 0) (qe-atom-value t r)))
(define (qe-atom-value x r)
  (cond ((and (qe-int? x) (qe-imm? x)) (qe-emit (op-code "LoadI") r x 0 0))
        ((= (kind x) "boolean") (qe-emit (op-code "LoadBool") r (if x 1 0) 0 0))
        ((= (kind x) "nil") (qe-emit (op-code "LoadNil") r 0 0 0))
        (else (qe-emit (op-code "LoadK") r (qe-const x) 0 0))))
; (quote x) into r: a string literal is a constant even when it spells nil.
(define (qe-atom-quote q r)
  (let ((x (get q 2)))
    (if (and (= x QE-NIL) (not (quoted-str? q)))
        (qe-emit (op-code "LoadNil") r 0 0 0)
        (qe-atom-value x r))))

(define (qe-variable name dst)
  (let ((v (qe-resolve name)))
    (cond ((and (qe-local? v) (>= dst 0))
           (if (not (= v dst)) (qe-emit (op-code "Move") dst v 0 0)))
          ((qe-local? v) (qe-emit (op-code "Return1") v 0 0 0))
          ((= v QE-GLOBAL) (let ((r (qe-into dst)))
                             (qe-global (op-code "GetGlobal") r name)
                             (qe-done dst r)))
          (else (qe-op-into dst (op-code "GetUpval") (- v QE-UPVAL) 0 0)))))

; The variable a form names: a symbol other than nil.
(define (qe-var-name e) (and (qe-sym? e) (not (qe-nil-sym? e)) e))

; An operand's register: a local's own, or a fresh temporary holding its value.
(define (qe-operand e)
  (let ((v (if (qe-var-name e) (qe-resolve e) QE-GLOBAL)))
    (if (qe-local? v)
        v
        (let ((r (qe-temp)))
          (qe-expr e r)
          r))))

; ---- calls and the forms that need operands in consecutive registers above a base ----

; An output: (0 dst) for a destination, (1 c) for c results from the base.
(define (qe-out-dst dst) (list 0 dst))
(define (qe-out-results c) (list 1 c))
(define (qe-out-base out)
  (if (= (get out 1) 0) (qe-base (get out 2)) (qe-temp)))

(define (qe-call head x from dst)
  (if (and (= dst QE-TAIL) (qe-self-jump? head x from))
      nil
      (qe-call-to head x from (qe-out-dst dst) #f)))

; A tail call of the lambda being compiled, by the name it is the one value of, is a jump to its
; start with the arguments in the parameters' registers. It needs fixed arity and no captured local.
(define (qe-self-jump? head x from)
  (let ((f QE-F))
    (cond ((get f QE-F-VARARG) #f)
          ((not (= (get f QE-F-ME) head)) #f)
          ((not (= (qe-nargs x from) (get f QE-F-ARITY))) #f)
          ((qe-captured-from 0) #f)
          ((not (>= (qe-resolve head) QE-UPVAL)) #f)
          (else (let ((m (qe-mark)) (first (qe-mark)) (i 0) (n (qe-nargs x from)))
                  (qe-operands x from n #f #f)
                  (while (< i n)
                    (qe-emit (op-code "Move") i (+ first i) 0 0)
                    (set! i (+ i 1)))
                  (qe-patch-to (qe-jump) 0)
                  (qe-restore m)
                  #t)))))

; A call whose results go to out (open: the last argument passes all its values); its base.
(define (qe-call-to head x from out open)
  (let ((m (qe-mark)) (base (qe-out-base out)) (emit-op (and (qe-sym? head) (= head "emit") (not (qe-bound? "emit")))) (n (qe-nargs x from)))
    (qe-expr head base)
    (let ((open2 (if emit-op
                     (qe-operands x from n open
                       (fn (i a r)
                         (let ((op (and (= i 2) (qe-string-literal a) (op-code (qe-string-literal a)))))
                           (if op
                               (do (qe-emit (op-code "LoadI") r op 0 0) #t)
                               #f))))
                     (qe-operands x from n open #f))))
      (let ((pc (qe-finish-call base (+ n 1) open2 out)))
        (qe-note pc QE-CALLEE head)
        (qe-restore m)
        base))))

; The call of base with the n values above it (all of them when open), for out; its pc.
(define (qe-finish-call base n open out)
  (let ((pc (qe-pc)) (b (if open QE-ALL n)))
    (cond ((= (get out 1) 1) (qe-emit (op-code "Call") base b (get out 2) 0))
          ((= (get out 2) QE-TAIL) (qe-emit (op-code "TailCall") base b 0 0))
          ((= (get out 2) QE-EFFECT) (qe-emit (op-code "Call") base b QE-NO-RESULTS 0))
          (else (qe-emit (op-code "Call") base b QE-ONE-RESULT 0)
                (qe-deliver base (get out 2))))
    pc))

; Each of items into a fresh register, the last one with all its values when open and it is
; multi-valued; special (i a r, 1-based i) may compile an item itself. Whether it was open.
(define (qe-operands x from n open special)
  (let ((i 1) (all #f))
    (while (and (<= i n) (not all))
      (let ((a (qe-nth x from i)))
        (if (and open (= i n) (qe-multi? a))
            (do (qe-results a QE-ALL) (set! all #t))
            (let ((r (qe-temp)))
              (if (not (and special (special i a r)))
                  (qe-expr a r)))))
      (set! i (+ i 1)))
    all))

(define (qe-send-to obj name x from out open)
  (let ((k (qe-string-literal name)))
    (if (not k) (fail "qc: (send obj \"name\" args...) needs a constant name"))
    (let ((m (qe-mark)) (base (qe-out-base out)))
      (let ((o (qe-operand obj)) (kk (qe-const k)) (site (qe-site)))
        (qe-emit (op-code "SelfOp") base o kk site)
        (qe-note-operands obj #f)
        (qe-restore (+ base 1))
        (qe-temp)
        (let ((n (qe-nargs x from))
               (o2 (qe-operands x from n open #f))
               (pc (qe-finish-call base (+ n 2) o2 out)))
          (qe-note-method pc k)
          (qe-restore m)
          base)))))

(define (qe-send obj name x from dst)
  (qe-send-to obj name x from (qe-out-dst dst) #f))

; A call of the vararg view `native` with the fixed arguments, then all the varargs; its base.
(define (qe-va-call native fixed out)
  (let ((m (qe-mark)) (base (qe-out-base out)))
    (qe-global (op-code "GetGlobal") base native)
    (qe-operands fixed 1 (len fixed) #f #f)
    (qe-all-varargs QE-ALL)
    (qe-finish-call base 0 #t out)
    (qe-restore m)
    base))

; `(...)` with c results from a fresh register; that register.
(define (qe-all-varargs c)
  (let ((r (qe-temp)))
    (qe-emit (op-code "VarArg") r 0 c 0)
    r))

; `(get-va i)`: a constant i reads the varargs up to it in place.
(define (qe-get-va i dst)
  (if (and (qe-int? i) (>= i 0) (<= i 255))
      (let ((m (qe-mark)) (base (qe-base dst)) (j 0))
        (qe-restore base)
        (while (<= j i)
          (qe-temp)
          (set! j (+ j 1)))
        (qe-emit (op-code "VarArg") base 0 (+ i 2) 0)
        (qe-deliver (+ base i) dst)
        (qe-restore m))
      (qe-va-call "va%get" (list i) (qe-out-dst dst))))

(define (qe-varargs dst)
  (if (= dst QE-TAIL)
      (let ((m (qe-mark)))
        (qe-all-varargs QE-ALL)
        (qe-emit (op-code "Return") m QE-ALL 0 0)
        (qe-restore m))
      (qe-op-into dst (op-code "VarArg") 0 2 0)))

; The values of e in n fresh registers (nil past its values): the first register.
(define (qe-values e n)
  (let ((base (if (qe-multi? e)
                  (qe-results e (+ n 1))
                  (let ((r (qe-temp)))
                    (qe-expr e r)
                    (if (> n 1) (qe-emit (op-code "LoadNil") (+ r 1) (- n 2) 0 0))
                    r))))
    (qe-restore base)
    (let ((i 0))
      (while (< i n)
        (qe-temp)
        (set! i (+ i 1))))
    base))

; Whether e is multi-valued: `(...)`, a call or a send, not a special form or operator.
(define (qe-multi? e)
  (cond ((not (qe-node? e)) #f)
        ((qe-at-form? e) (qe-multi? (get e 3)))
        ((= (len e) 0) #f)
        (else (let ((h (get e 1)))
                (cond ((not (qe-sym? h)) #t)
                      ((or (= h "...") (= h "send") (= h "call*") (= h "va-from")) #t)
                      ((qe-bound? h) #t)
                      (else (not (or (get QE-SPECIAL-NAMES h) (qe-operator-name? h)))))))))

; The values of e's call, send or `(...)` from a fresh base (c as Call's c); that base.
(define (qe-results e c)
  (if (qe-at-form? e)
      (qe-at-line (get e 2) (fn () (qe-results (get e 3) c)))
      (let ((n (len e)) (h (qe-head-name e)))
        (cond ((and (= h "...") (= n 1)) (qe-all-varargs c))
              ((and (= h "va-from") (= n 2)) (qe-va-call "va%from" (qe-range e 2 2) (qe-out-results c)))
              ((and (= h "send") (>= n 3)) (qe-send-to (get e 2) (get e 3) e 4 (qe-out-results c) #f))
              ((and (= h "call*") (>= n 2)) (qe-call-to (get e 2) e 3 (qe-out-results c) #t))
              ((>= n 1) (qe-call-to (get e 1) e 2 (qe-out-results c) #f))
              (else (fail "qc: () is not an expression"))))))

; The head of a form's items as a special form would see it: its name when it is not shadowed
; (a bound `...` still is).
(define (qe-head-name items)
  (let ((h (get items 1)))
    (if (and (qe-sym? h) (or (not (qe-bound? h)) (= h "...")))
        h
        #f)))

; ---- operators: each compiled to one op (or a fused compare-and-jump) ----

; Binary ops by head: the op, the right-constant form of an arithmetic op with a constant right.
(define QE-BINARY (table))
(define QE-UNARY (table))
(define QE-WITH-CONSTANT (table))
(define QE-COMPARE (table))
(define QE-SPECIAL (table))
(define QE-SPECIAL-NAMES (table))
(define QE-OPERATOR-NAMES (table))

(define (qe-binary-op h) (get QE-BINARY h))
(define (qe-unary-op h) (get QE-UNARY h))
(define (qe-comparison h) (get QE-COMPARE h))
(define (qe-single-op? h)
  (or (qe-binary-op h) (qe-unary-op h) (qe-comparison h) (get QE-READ-THEN-WRITE h)))
(define (qe-operator-name? h)
  (or (qe-single-op? h) (get QE-OPERATOR-NAMES h)))
(define QE-READ-THEN-WRITE (table))
(define QE-COMMUTATIVE (table))

; An operator form with arguments x from index from; whether h was one.
(define (qe-operator h x from dst)
  (let ((n (qe-nargs x from)))
    (cond ((and (= h "at") (= n 2) (qe-int? (qe-nth x from 1)))
           (qe-at-line (qe-nth x from 1) (fn () (qe-expr (qe-nth x from 2) dst)))
           #t)
          ((and (= n 1) (qe-unary-op h))
           (let ((r (qe-into dst)))
             (qe-unary (qe-unary-op h) (qe-nth x from 1) r)
             (qe-done dst r))
           #t)
          ((and (= n 2) (qe-binary-op h))
           (let ((r (qe-into dst)))
             (qe-binary h (qe-nth x from 1) (qe-nth x from 2) r)
             (qe-done dst r))
           #t)
          ((and (= n 2) (qe-comparison h))
           (let ((r (qe-into dst)))
             (qe-boolean h (qe-nth x from 1) (qe-nth x from 2) r)
             (qe-done dst r))
           #t)
          ((and (= h "get") (= n 2))
           (let ((r (qe-into dst)))
             (qe-get (qe-nth x from 1) (qe-nth x from 2) r)
             (qe-done dst r))
           #t)
          ((and (= h "put!") (= n 3))
           (qe-put (qe-nth x from 1) (qe-nth x from 2) (qe-nth x from 3))
           (qe-nil dst)
           #t)
          ((and (= h "..") (>= n 2))
           (let ((r (qe-into dst)))
             (qe-concat x from r)
             (qe-done dst r))
           #t)
          ((and (= h "table") (= n 0))
           (qe-op-into dst (op-code "NewTable") 0 0 0)
           #t)
          ((= h "list") (qe-list-of x from #f dst) #t)
          ((= h "list*") (qe-list-of x from #t dst) #t)
          (else #f))))

(define (qe-unary op x r)
  (let ((m (qe-mark)) (b (qe-operand x)))
    (qe-restore m)
    (qe-emit op r b 0 0)
    (qe-note-operands x #f)))

; x op y into r: an immediate (`+`/`-` by a small constant) or constant form when one applies.
(define (qe-binary h l rr r)
  (let ((m (qe-mark))
         (swap (and (get QE-COMMUTATIVE h) (qe-number? l) (not (qe-number? rr))))
         (x (if swap rr l))
         (y (if swap l rr))
         (imm (cond ((or (= h "+") (= h "int+")) (if (qe-imm? y) y #f))
                    ((or (= h "-") (= h "int-")) (if (and (qe-imm? y) (> y QE-IMM-MIN)) (- 0 y) #f))
                    (else #f))))
    (cond (imm (let ((a (qe-operand x)))
                 (qe-restore m)
                 (qe-emit (op-code "AddI") r a imm 0)))
          ((and (get QE-WITH-CONSTANT h) (qe-number? y))
           (let ((a (qe-operand x)))
             (qe-restore m)
             (qe-emit (get QE-WITH-CONSTANT h) r a (qe-literal y) 0)))
          (else (let ((a (qe-operand x)))
                  (let ((b (qe-operand y)))
                    (qe-restore m)
                    (qe-emit (qe-binary-op h) r a b 0)))))
    (qe-note-operands x y)))

(define (qe-get t k r)
  (let ((m (qe-mark)) (tb (qe-operand t)))
    (cond ((qe-string-literal k)
           (let ((kk (qe-const (qe-string-literal k))) (site (qe-site)))
             (qe-emit (op-code "GetField") r tb kk site)))
          ((qe-imm? k) (qe-emit (op-code "GetIndexI") r tb k 0))
          (else (let ((kr (qe-operand k)))
                  (qe-emit (op-code "GetIndex") r tb kr 0))))
    (qe-note-operands t #f)
    (qe-restore m)))

(define (qe-put t k v)
  (let ((m (qe-mark)) (tb (qe-operand t)))
    (cond ((qe-string-literal k)
           (let ((kk (qe-const (qe-string-literal k))) (vr (qe-operand v)) (site (qe-site)))
             (qe-emit (op-code "SetField") tb kk vr site)))
          ((qe-imm? k)
           (let ((vr (qe-operand v)))
             (qe-emit (op-code "SetIndexI") tb k vr 0)))
          (else (let ((kr (qe-operand k)) (vr (qe-operand v)))
                  (qe-emit (op-code "SetIndex") tb kr vr 0))))
    (qe-note-operands t #f)
    (qe-restore m)))

; `(.. a b ...)`: the operands in consecutive registers, one Concat.
(define (qe-concat x from r)
  (let ((m (qe-mark)) (n (qe-nargs x from)) (i 1))
    (while (<= i n)
      (let ((t (qe-temp)))
        (qe-expr (qe-nth x from i) t))
      (set! i (+ i 1)))
    (qe-restore m)
    (qe-emit (op-code "Concat") r m (+ m (- n 1)) 0)))

; `(list a b ...)`: a 1-based array table; `(list* ...)` (open) takes all of the last item's values.
(define (qe-list-of x from open dst)
  (let ((m (qe-mark)) (base (qe-base dst)) (n (qe-nargs x from)) (chunks (// (+ n (- QE-FLUSH 1)) QE-FLUSH)) (k 0))
    (qe-emit (op-code "NewTable") base (if (> n 65535) 65535 n) 0 0)
    (while (< k chunks)
      (let ((lo (+ (* k QE-FLUSH) 1))
             (hi (if (< (+ lo (- QE-FLUSH 1)) n) (+ lo (- QE-FLUSH 1)) n))
             (cnt (+ (- hi lo) 1))
             (all (qe-operands x (+ from (- lo 1)) cnt (and open (= (+ k 1) chunks)) #f)))
        (qe-emit (op-code "SetList") base (if all QE-ALL cnt) (* k QE-FLUSH) 0)
        (qe-restore (+ base 1)))
      (set! k (+ k 1)))
    (qe-deliver base dst)
    (qe-restore m)))

; ---- tests: a condition compiled to jumps taken when its truth is jump-if ----

(define (qe-eq-constant? t)
  (or (qe-string-literal t) (qe-number? t) (qe-nil-sym? t)))

; The fused compare-and-jump of `h` on l and r, taken when it is jump-if.
(define (qe-compare-jump h l r jump-if)
  (let ((cmp (get QE-COMPARE h))
         (flag (if jump-if 0 1))
         (m (qe-mark))
         (j 0))
    (cond ((qe-imm? r)
           (let ((a (qe-operand l)))
             (set! j (qe-emit-pc (get cmp 2) a r flag 0))))
          ((qe-imm? l)
           (let ((a (qe-operand r)))
             (set! j (qe-emit-pc (get cmp 3) a l flag 0))))
          ((and (= (get cmp 1) (op-code "Jeq")) (or (qe-eq-constant? r) (qe-eq-constant? l)))
           (let ((x (if (qe-eq-constant? r) l r))
                  (k (if (qe-eq-constant? r) r l))
                  (a (qe-operand x))
                  (kk (qe-literal k)))
             (set! j (qe-emit-pc (op-code "JeqK") a kk flag 0))))
          (else (let ((x (if (get cmp 4) r l))
                       (y (if (get cmp 4) l r))
                       (a (qe-operand x))
                       (b (qe-operand y)))
                  (set! j (qe-emit-pc (get cmp 1) a b flag 0)))))
    (qe-restore m)
    j))

; A condition's jumps: taken when e's truth is jump-if.
(define (qe-test e jump-if)
  (let ((h (and (qe-node? e) (qe-sym? (get e 1)) (not (qe-bound? (get e 1))) (get e 1))))
    (cond ((and h (= h "not") (= (len e) 2)) (qe-test (get e 2) (not jump-if)))
          ((and h (= h "and")) (qe-test-logic #t (qe-from e 2) jump-if))
          ((and h (= h "or")) (qe-test-logic #f (qe-from e 2) jump-if))
          ((and h (qe-comparison h) (= (len e) 3))
           (list (qe-compare-jump h (get e 2) (get e 3) jump-if)))
          (else (let ((m (qe-mark)) (r (qe-operand e)))
                  (qe-restore m)
                  (list (qe-emit-pc (op-code "Test") r 0 (if jump-if 0 1) 0)))))))

; `and` (all) or `or` as a test: an operand that decides the whole test jumps out; the others
; fall through to the next operand.
(define (qe-test-logic all args jump-if)
  (let ((n (len args)))
    (if (= n 0)
        (qe-test (if all #t #f) jump-if)
        (let ((out (table)) (next (table)) (i 1) (decides (not (= jump-if all))))
          (while (< i n)
            (let ((js (qe-test (get args i) (not all))))
              (if decides (qe-append out js) (qe-append next js)))
            (set! i (+ i 1)))
          (qe-append out (qe-test (get args n) jump-if))
          (qe-land next)
          out))))

; A comparison's value as a boolean in r.
(define (qe-boolean h l rr r)
  (let ((no (list (qe-compare-jump h l rr #f))))
    (qe-emit (op-code "LoadBool") r 1 0 0)
    (let ((done (qe-jump)))
      (qe-land no)
      (qe-emit (op-code "LoadBool") r 0 0 0)
      (qe-land (list done)))))

; Tests c, compiles then when it holds and other (or nothing) when not.
(define (qe-branch c dst then other)
  (let ((no (qe-test c #f)))
    (then)
    (if (not other)
        (qe-land no)
        (let ((done (if (not (= dst QE-TAIL)) (list (qe-jump)) (list))))
          (qe-land no)
          (other)
          (qe-land done)))))

(define (qe-if args dst)
  (qe-arity "if" args 2 3)
  (let ((other (if (or (= (len args) 3) (not (= dst QE-EFFECT)))
                   (fn () (qe-expr (if (= (len args) 3) (get args 3) QE-NIL) dst))
                   #f)))
    (qe-branch (get args 1) dst (fn () (qe-expr (get args 2) dst)) other)))

(define (qe-cond clauses dst)
  (if (= (len clauses) 0)
      (qe-nil dst)
      (let ((clause (get clauses 1)) (rest (qe-from clauses 2)) (test (get clause 1)) (body (qe-from clause 2)))
        (if (and (qe-sym? test) (= test "else"))
            (qe-body body dst)
            (qe-branch test dst (fn () (qe-body body dst))
                       (if (or (> (len rest) 0) (not (= dst QE-EFFECT)))
                           (fn () (qe-cond rest dst))
                           #f))))))

; `and` (all) or `or` for a value: each operand into the destination until one decides.
(define (qe-logic all args dst)
  (let ((n (len args)))
    (if (= n 0)
        (let ((r (qe-into dst)))
          (qe-atom-value (if all #t #f) r)
          (qe-done dst r))
        (let ((last (get args n)) (init (qe-range args 1 (- n 1))))
          (cond ((= dst QE-EFFECT)
                 (let ((decided (qe-test-logic all init (not all))))
                   (qe-expr last QE-EFFECT)
                   (qe-land decided)))
                ((= dst QE-TAIL)
                 (let ((r (qe-temp)))
                   (let ((done (qe-deciders all init r)))
                     (qe-expr last QE-TAIL)
                     (qe-land done)
                     (qe-emit (op-code "Return1") r 0 0 0)
                     (qe-restore r))))
                (else (let ((r (qe-into dst)))
                        (let ((done (qe-deciders all init r)))
                          (qe-expr last r)
                          (qe-land done))
                        (qe-done dst r))))))))

; Each operand into r, with a jump taken when it decides an `and` (all) or `or`.
(define (qe-deciders all operands r)
  (let ((done (table)) (i 1))
    (while (<= i (len operands))
      (qe-expr (get operands i) r)
      (qe-push done (qe-emit-pc (op-code "Test") r 0 (if all 1 0) 0))
      (set! i (+ i 1)))
    done))

; ---- specials: binding, functions, assignment, loops, and quotation ----

(define (qe-arity form args lo hi)
  (let ((n (len args)))
    (if (or (< n lo) (> n hi))
        (fail (.. "qc: (" form " ...) takes " lo " to " hi " arguments, got " n)))))

; `(define name e)` or `(define (name params...) body...)`: a global.
(define (qe-define args dst)
  (if (= (len args) 0) (fail "qc: (define) needs a name"))
  (let ((target (get args 1)) (rest (qe-from args 2)) (m (qe-mark)) (r (qe-temp)) (name nil))
    (if (qe-node? target)
        (let ((nm (get target 1)))
          (if (not nm) (fail "qc: (define ()) needs a name"))
          (set! name nm)
          (qe-closure nm (qe-from target 2) rest r))
        (do (qe-arity "define" args 2 2)
            (set! name target)
            (let ((f (qe-as-fn (get rest 1))))
              (if f (qe-lambda-into name f r) (qe-expr (get rest 1) r)))))
    (qe-global (op-code "SetGlobal") r name)
    (qe-restore m)
    (qe-nil dst)))

; The args of a (fn params body...) form, or #f.
(define (qe-as-fn e) (and (qe-head? e "fn") (qe-from e 2)))

; The closure of (fn params body...) into r, for name.
(define (qe-lambda-into name args r)
  (qe-closure name (qe-from (get args 1) 1) (qe-from args 2) r))

; Compiles a nested function and makes its closure in r.
(define (qe-closure name params body r)
  (let ((vararg (and (> (len params) 0) (= (get params (len params)) "...")))
         (ps (if vararg (qe-range params 1 (- (len params) 1)) params))
         (p (qe-function name ps vararg body)))
    (qe-emit (op-code "Closure") r (child (qe-p) p) 0 0)))

; (let ((x e) ...) body...): sequential binding; a fn sees its own name, for recursion. The binding
; the body ends by naming lives in the destination when that is the top temporary.
(define (qe-let args dst)
  (let ((bindings (get args 1)) (body (qe-from args 2)) (kept (get QE-F QE-F-NVARS)) (m (qe-mark))
         (last-name (qe-var-name (qe-edge-form body #t)))
         (result (and last-name (>= dst 0) (= (+ dst 1) m) last-name))
         (i 1))
    (while (<= i (len bindings))
      (let ((binding (get bindings i)) (name (get binding 1)) (e (get binding 2)))
        (if (not (= (len binding) 2)) (fail "qc: a let binding is (name expr)"))
        (let ((alias (qe-alias-of name e)))
          (if alias
              (qe-push-local name alias #t)
              (let ((r (if (and (>= dst 0) result (= result name)) dst (qe-temp))))
                (qe-bind name e r body)))))
      (set! i (+ i 1)))
    (qe-body body dst)
    (qe-end-scope kept m dst)))

; The register a name may share with e: e's, when e is a local of this function and nothing
; assigns either name, so the two always hold one value.
(define (qe-alias-of name e)
  (if (or (qe-bound-of e) (qe-bound-of name) (not (qe-sym? e)))
      #f
      (let ((v (qe-resolve e)))
        (if (qe-local? v) v #f))))

; Binds name to e in register r for body.
(define (qe-bind name e r body)
  (let ((f (qe-as-fn e)))
    (if f
        (do (qe-declare name r)
            (qe-lambda-into name f r))
        (do (if (not (and (qe-nil-sym? e) (qe-first-sets-fn body name)))
                (qe-expr e r))
            (qe-declare name r)))))

; Whether body starts by setting name to a function.
(define (qe-first-sets-fn body name)
  (let ((e (qe-edge-form body #f)))
    (and e (qe-head? e "set!") (= (len e) 3) (not (qe-bound? "set!"))
         (= (get e 2) name) (qe-as-fn (get e 3)) #t)))

; The first (or with last, the last) form of a body, inside any do it starts (ends) with.
(define (qe-edge-form body last)
  (let ((n (len body)))
    (if (= n 0)
        #f
        (let ((e (if last (get body n) (get body 1))))
          (if (and (qe-head? e "do") (not (qe-bound? "do")))
              (qe-edge-form (qe-from e 2) last)
              e)))))

; (letrec* ((name e)...) body...): every name is a register, nil until its init runs; the inits run
; in order and each sees every name.
(define (qe-letrec args dst)
  (let ((bindings (get args 1)) (body (qe-from args 2)) (kept (get QE-F QE-F-NVARS)) (m (qe-mark))
         (names (table)) (exprs (table)) (regs (table)) (i 1))
    (while (<= i (len bindings))
      (let ((binding (get bindings i)) (name (get binding 1)))
        (if (not (= (len binding) 2)) (fail "qc: a letrec* binding is (name expr)"))
        (let ((j 1))
          (while (< j i)
            (if (= (get names j) name) (fail (.. "qc: letrec* binds " name " twice")))
            (set! j (+ j 1))))
        (put! names i name)
        (put! exprs i (get binding 2)))
      (set! i (+ i 1)))
    (set! i 1)
    (while (<= i (len names))
      (let ((r (qe-temp)))
        (qe-nil r)
        (qe-declare (get names i) r)
        (put! regs i r))
      (set! i (+ i 1)))
    (set! i 1)
    (while (<= i (len names))
      (let ((f (qe-as-fn (get exprs i))))
        (if f
            (qe-lambda-into (get names i) f (get regs i))
            (qe-expr (get exprs i) (get regs i))))
      (set! i (+ i 1)))
    (qe-body body dst)
    (qe-end-scope kept m dst)))

; `(set! name e)`: assigns a local, an upvalue or a global; nil.
(define (qe-set target e dst)
  (let ((m (qe-mark)) (var (qe-resolve target)) (f (qe-as-fn e)))
    (if (and f (not (= var QE-GLOBAL)) (= (qe-bound-of target) 1))
        (set! QE-PENDING-ME target))
    (cond ((and (qe-local? var) (qe-writes-last? e)) (qe-expr e var))
          ((and (qe-local? var) f) (qe-lambda-into target f var))
          ((qe-local? var)
           (let ((t (qe-operand e)))
             (qe-emit (op-code "Move") var t 0 0)))
          ((= var QE-GLOBAL)
           (let ((t (qe-operand e)))
             (qe-global (op-code "SetGlobal") t target)))
          (else (let ((t (qe-operand e)))
                  (qe-emit (op-code "SetUpval") t (- var QE-UPVAL) 0 0))))
    (set! QE-PENDING-ME #f)
    (qe-restore m)
    (qe-nil dst)))

; Whether compiling e writes its destination only after reading every operand.
(define (qe-writes-last? e)
  (if (qe-node? e)
      (let ((h (get e 1))) (and (qe-sym? h) (qe-single-op? h) #t))
      #t))

(define (qe-while args dst)
  (let ((c (get args 1)) (body (qe-from args 2)) (start (qe-pc))
         (exits (if (= c #t) (table) (qe-test c #f)))
         (base (qe-mark))
         (breaks (qe-looped base (fn () (qe-body body QE-EFFECT)))))
    (qe-patch-to (qe-jump) start)
    (qe-land exits)
    (qe-land breaks)
    (qe-nil dst)))

; (for (i start limit [step]) body...): ForPrep and ForLoop keep the state at R[a..a+2], i at a+3.
(define (qe-for args dst)
  (let ((hl (qe-from (get args 1) 1)) (body (qe-from args 2)))
    (if (= (len hl) 0) (fail "qc: (for) needs (i start limit [step])"))
    (let ((name (get hl 1)) (bounds (qe-from hl 2)))
      (qe-arity "for" bounds 2 3)
      (let ((kept (get QE-F QE-F-NVARS)) (m (qe-mark)) (a (qe-temp)) (i 2))
        (qe-expr (get bounds 1) a)
        (while (<= i (len bounds))
          (let ((r (qe-temp)))
            (qe-expr (get bounds i) r))
          (set! i (+ i 1)))
        (if (= (len bounds) 2)
            (let ((r (qe-temp))) (qe-emit (op-code "LoadI") r 1 0 0)))
        (let ((prep (qe-emit-pc (op-code "ForPrep") a 0 0 0)) (iv (qe-temp)))
          (qe-declare name iv)
          (let ((start (qe-pc))
                 (breaks (qe-looped iv (fn () (qe-body body QE-EFFECT)))))
            (qe-end-scope kept iv QE-EFFECT)
            (qe-patch-to (qe-emit-pc (op-code "ForLoop") a 0 0 0) start)
            (qe-land (list prep))
            (qe-land breaks)
            (qe-restore m)
            (qe-nil dst)))))))

; (forin (names...) (f [s [ctl]]) body...): Lua 5.4's generic for; each step is a TForCall and a
; TForLoop, the names from R[a+4].
(define (qe-forin args dst)
  (let ((names (qe-from (get args 1) 1)) (triple (qe-from (get args 2) 1)) (body (qe-from args 3)))
    (qe-arity "forin" triple 1 3)
    (if (= (len names) 0) (fail "qc: (forin) needs names"))
    (let ((kept (get QE-F QE-F-NVARS)) (m (qe-mark)) (a (qe-temp)) (i 0))
      (while (< i QE-FORIN-STATE)
        (let ((r (if (= i 0) a (qe-temp))))
          (cond ((<= (+ i 1) (len triple)) (qe-expr (get triple (+ i 1)) r))
                ((< i QE-FORIN-CLOSING) (qe-emit (op-code "LoadNil") r 0 0 0))
                (else nil)))
        (set! i (+ i 1)))
      (let ((prep (qe-emit-pc (op-code "TForPrep") a 0 0 0)) (first (+ a QE-FORIN-STATE)) (j 1))
        (while (<= j (len names))
          (let ((r (qe-temp)))
            (qe-declare (get names j) r))
          (set! j (+ j 1)))
        (let ((start (qe-pc))
               (breaks (qe-looped first (fn () (qe-body body QE-EFFECT)))))
          (qe-end-scope kept first QE-EFFECT)
          (qe-land (list prep))
          (qe-emit (op-code "TForCall") a 0 (len names) 0)
          (qe-patch-to (qe-emit-pc (op-code "TForLoop") a 0 0 0) start)
          (qe-land breaks)
          (qe-restore m)
          (qe-nil dst))))))

; Compiles body as the loop whose locals start at base; the breaks it emitted.
(define (qe-looped base body)
  (let ((rec (list base (table))) (nl (get QE-F QE-F-NLABELS)) (nv (get QE-F QE-F-NVARS)) (n (+ (get QE-F QE-F-NLOOPS) 1)))
    (put! (get QE-F QE-F-LOOPS) n rec)
    (put! QE-F QE-F-NLOOPS n)
    (body)
    (qe-drop-labels nl nv)
    (put! QE-F QE-F-NLOOPS (- n 1))
    (get rec QE-L-BREAKS)))

(define (qe-break)
  (let ((n (get QE-F QE-F-NLOOPS)))
    (if (= n 0) (fail "qc: (break) outside a loop"))
    (let ((top (get (get QE-F QE-F-LOOPS) n)) (base (get top QE-L-BASE)))
      (if (qe-captured-from base) (qe-emit (op-code "Close") base 0 0 0))
      (qe-push (get top QE-L-BREAKS) (qe-jump)))))

; (return e...): no value, a tail call or expression, or several values. open: (return* ...)
; returns all of the last one's.
(define (qe-return args open)
  (let ((n (len args)))
    (cond ((= n 0) (qe-emit (op-code "Return0") 0 0 0 0))
          ((and (= n 1) (not (and open (qe-varargs-form? (get args 1)))))
           (qe-expr (get args 1) QE-TAIL))
          (else (let ((m (qe-mark)) (o (qe-operands args 1 n open #f)))
                  (qe-emit (op-code "Return") m (if o QE-ALL (+ n 1)) 0 0)
                  (qe-restore m))))))

; (get-va i)/(va-from i)/(nargs) are calls of the vararg view, for the forms this file names.

; (let-values ((names...) e) body...): the names bound to e's first values.
(define (qe-let-values args dst)
  (let ((binding (get args 1)) (body (qe-from args 2)))
    (if (not (= (len binding) 2)) (fail "qc: (let-values ((names...) e) body...)"))
    (let ((nlist (qe-from (get binding 1) 1)) (kept (get QE-F QE-F-NVARS)) (m (qe-mark))
           (base (qe-values (get binding 2) (len nlist))) (i 1))
      (while (<= i (len nlist))
        (qe-declare (get nlist i) (+ base (- i 1)))
        (set! i (+ i 1)))
      (qe-body body dst)
      (qe-end-scope kept m dst))))

; (set-values! (names...) e): assigns e's first values to the names; nil.
(define (qe-set-values args dst)
  (qe-arity "set-values!" args 2 2)
  (let ((names (qe-from (get args 1) 1)) (m (qe-mark)) (base (qe-values (get args 2) (len names))) (i 1))
    (while (<= i (len names))
      (qe-store (get names i) (+ base (- i 1)))
      (set! i (+ i 1)))
    (qe-restore m)
    (qe-nil dst)))

(define (qe-store name src)
  (let ((v (qe-resolve name)))
    (cond ((qe-local? v) (qe-emit (op-code "Move") v src 0 0))
          ((= v QE-GLOBAL) (qe-global (op-code "SetGlobal") src name))
          (else (qe-emit (op-code "SetUpval") src (- v QE-UPVAL) 0 0)))))

; `(label name)` and `(goto name)`: a goto jumps to a visible label of its function; a goto leaving
; the scope of a captured local closes its upvalue. A label resolves the gotos waiting for it.
(define (qe-find-label name)
  (let ((i (get QE-F QE-F-NLABELS)) (hit #f))
    (while (and (> i 0) (not hit))
      (if (= (get (get (get QE-F QE-F-LABELS) i) QE-LB-NAME) name) (set! hit (get (get QE-F QE-F-LABELS) i)))
      (set! i (- i 1)))
    hit))

(define (qe-label args)
  (if (not (= (len args) 1)) (fail "qc: (label name)"))
  (let ((name (get args 1)))
    (if (qe-find-label name) (fail (.. "qc: label '" name "' already defined")))
    (let ((pc (qe-pc)) (level (qe-mark)) (nlocals (get QE-F QE-F-NVARS))
           (hits (table)) (rest (table)) (i 1) (ng (get QE-F QE-F-NGOTOS)) (j 1))
      (while (<= i ng)
        (let ((g (get (get QE-F QE-F-GOTOS) i)))
          (if (= (get g QE-G-NAME) name) (qe-push hits g) (qe-push rest g)))
        (set! i (+ i 1)))
      (qe-set-gotos rest)
      (while (<= j (len hits))
        (let ((g (get hits j)))
          (if (< (get g QE-G-LEVEL) level) (fail (.. "qc: <goto " name "> jumps into the scope of a local")))
          (if (get g QE-G-CLOSE) (patch-a (qe-p) (get g QE-G-CLOSE) level))
          (qe-patch-to (get g QE-G-JMP) pc))
        (set! j (+ j 1)))
      (qe-push-label (list name pc level nlocals)))))

(define (qe-set-gotos gotos)
  (put! QE-F QE-F-GOTOS gotos)
  (put! QE-F QE-F-NGOTOS (len gotos)))
(define (qe-push-label l)
  (let ((n (+ (get QE-F QE-F-NLABELS) 1)))
    (put! (get QE-F QE-F-LABELS) n l)
    (put! QE-F QE-F-NLABELS n)))

(define (qe-goto args)
  (if (not (= (len args) 1)) (fail "qc: (goto name)"))
  (let ((name (get args 1)) (level (qe-mark)) (lb (qe-find-label name)))
    (if lb
        (let ((to (get lb QE-LB-LEVEL)) (j 0))
          (if (qe-captured-from to) (qe-emit (op-code "Close") to 0 0 0))
          (set! j (qe-jump))
          (qe-patch-to j (get lb QE-LB-PC)))
        (let ((close (if (qe-captured-from 0) (qe-emit-pc (op-code "Close") 0 0 0 0) #f))
               (jmp (qe-jump))
               (n (+ (get QE-F QE-F-NGOTOS) 1)))
          (put! (get QE-F QE-F-GOTOS) n (list name jmp close level))
          (put! QE-F QE-F-NGOTOS n)))))

; Drops the labels defined since `nlabels`, or among locals past `kept`: their scope ended.
(define (qe-drop-labels nlabels kept)
  (let ((labels (get QE-F QE-F-LABELS)) (n (get QE-F QE-F-NLABELS)) (out (table)) (k 0) (i 1))
    (while (<= i n)
      (let ((l (get labels i)))
        (if (and (<= i nlabels) (<= (get l QE-LB-NVARS) kept))
            (do (set! k (+ k 1))
                (put! out k l))))
      (set! i (+ i 1)))
    (put! QE-F QE-F-LABELS out)
    (put! QE-F QE-F-NLABELS k)))

; ---- the special forms table ----

; Each special is (x args dst): x the whole form (quotation reads its node), args its arguments.
(put! QE-SPECIAL "define" (fn (x args dst) (qe-define args dst)))
(put! QE-SPECIAL "fn" (fn (x args dst) (let ((r (qe-into dst)))
                                         (qe-lambda-into "fn" args r)
                                         (qe-done dst r))))
(put! QE-SPECIAL "let" (fn (x args dst) (qe-let args dst)))
(put! QE-SPECIAL "letrec*" (fn (x args dst) (qe-letrec args dst)))
(put! QE-SPECIAL "if" (fn (x args dst) (qe-if args dst)))
(put! QE-SPECIAL "cond" (fn (x args dst) (qe-cond args dst)))
(put! QE-SPECIAL "and" (fn (x args dst) (qe-logic #t args dst)))
(put! QE-SPECIAL "or" (fn (x args dst) (qe-logic #f args dst)))
(put! QE-SPECIAL "do" (fn (x args dst) (qe-body args dst)))
(put! QE-SPECIAL "set!" (fn (x args dst) (qe-arity "set!" args 2 2) (qe-set (get args 1) (get args 2) dst)))
(put! QE-SPECIAL "while" (fn (x args dst) (qe-while args dst)))
(put! QE-SPECIAL "for" (fn (x args dst) (qe-for args dst)))
(put! QE-SPECIAL "forin" (fn (x args dst) (qe-forin args dst)))
(put! QE-SPECIAL "break" (fn (x args dst) (qe-arity "break" args 0 0) (qe-break)))
(put! QE-SPECIAL "return" (fn (x args dst) (qe-return args #f)))
(put! QE-SPECIAL "return*" (fn (x args dst) (qe-return args #t)))
(put! QE-SPECIAL "call*" (fn (x args dst)
  (if (= (len args) 0) (fail "qc: (call* f args...)"))
  (qe-call-to (get args 1) args 2 (qe-out-dst dst) #t)))
(put! QE-SPECIAL "..." (fn (x args dst) (qe-arity "..." args 0 0) (qe-varargs dst)))
(put! QE-SPECIAL "nargs" (fn (x args dst) (qe-arity "nargs" args 0 0) (qe-va-call "va%count" (list) (qe-out-dst dst))))
(put! QE-SPECIAL "get-va" (fn (x args dst) (qe-arity "get-va" args 1 1) (qe-get-va (get args 1) dst)))
(put! QE-SPECIAL "va-from" (fn (x args dst) (qe-arity "va-from" args 1 1) (qe-va-call "va%from" args (qe-out-dst dst))))
(put! QE-SPECIAL "let-values" (fn (x args dst) (qe-let-values args dst)))
(put! QE-SPECIAL "set-values!" (fn (x args dst) (qe-set-values args dst)))
(put! QE-SPECIAL "label" (fn (x args dst) (qe-label args) (qe-nil dst)))
(put! QE-SPECIAL "goto" (fn (x args dst) (qe-goto args)))
(put! QE-SPECIAL "send" (fn (x args dst)
  (if (< (len args) 2) (fail "qc: (send obj \"name\" args...)"))
  (qe-send (get args 1) (get args 2) args 3 dst)))
(put! QE-SPECIAL "quote" (fn (x args dst)
  (qe-arity "quote" args 1 1)
  (if (not (= dst QE-EFFECT)) (let ((r (qe-into dst)))
                                (qe-atom-quote x r)
                                (qe-done dst r)))))

; The heads that are special forms (`SPECIALS`), and the operator heads (`is_operator`'s).
(put! QE-SPECIAL-NAMES "define" #t)
(put! QE-SPECIAL-NAMES "fn" #t)
(put! QE-SPECIAL-NAMES "let" #t)
(put! QE-SPECIAL-NAMES "letrec*" #t)
(put! QE-SPECIAL-NAMES "if" #t)
(put! QE-SPECIAL-NAMES "cond" #t)
(put! QE-SPECIAL-NAMES "and" #t)
(put! QE-SPECIAL-NAMES "or" #t)
(put! QE-SPECIAL-NAMES "do" #t)
(put! QE-SPECIAL-NAMES "set!" #t)
(put! QE-SPECIAL-NAMES "while" #t)
(put! QE-SPECIAL-NAMES "for" #t)
(put! QE-SPECIAL-NAMES "forin" #t)
(put! QE-SPECIAL-NAMES "break" #t)
(put! QE-SPECIAL-NAMES "return" #t)
(put! QE-SPECIAL-NAMES "return*" #t)
(put! QE-SPECIAL-NAMES "call*" #t)
(put! QE-SPECIAL-NAMES "nargs" #t)
(put! QE-SPECIAL-NAMES "get-va" #t)
(put! QE-SPECIAL-NAMES "va-from" #t)
(put! QE-SPECIAL-NAMES "let-values" #t)
(put! QE-SPECIAL-NAMES "set-values!" #t)
(put! QE-SPECIAL-NAMES "label" #t)
(put! QE-SPECIAL-NAMES "goto" #t)
(put! QE-SPECIAL-NAMES "quote" #t)
(put! QE-OPERATOR-NAMES "put!" #t)
(put! QE-OPERATOR-NAMES "list" #t)
(put! QE-OPERATOR-NAMES "list*" #t)

(put! QE-READ-THEN-WRITE "get" #t)
(put! QE-READ-THEN-WRITE ".." #t)
(put! QE-READ-THEN-WRITE "table" #t)
(put! QE-READ-THEN-WRITE "quote" #t)

(put! QE-COMMUTATIVE "+" #t)
(put! QE-COMMUTATIVE "*" #t)

(put! QE-BINARY "+" (op-code "Add"))
(put! QE-BINARY "-" (op-code "Sub"))
(put! QE-BINARY "*" (op-code "Mul"))
(put! QE-BINARY "/" (op-code "Div"))
(put! QE-BINARY "//" (op-code "IDiv"))
(put! QE-BINARY "%" (op-code "Mod"))
(put! QE-BINARY "^" (op-code "Pow"))
; The typed forms (mix-spec's int+ int- int* float/): the same ops on integer and number operands.
(put! QE-BINARY "int+" (op-code "IAdd"))
(put! QE-BINARY "int-" (op-code "ISub"))
(put! QE-BINARY "int*" (op-code "IMul"))
(put! QE-BINARY "float/" (op-code "FDiv"))
(put! QE-BINARY "&" (op-code "BAnd"))
(put! QE-BINARY "|" (op-code "BOr"))
(put! QE-BINARY "~" (op-code "BXor"))
(put! QE-BINARY "<<" (op-code "Shl"))
(put! QE-BINARY ">>" (op-code "Shr"))
(put! QE-UNARY "-" (op-code "Unm"))
(put! QE-UNARY "~" (op-code "BNot"))
(put! QE-UNARY "not" (op-code "Not"))
(put! QE-UNARY "len" (op-code "Len"))

(put! QE-WITH-CONSTANT "+" (op-code "AddK"))
(put! QE-WITH-CONSTANT "-" (op-code "SubK"))
(put! QE-WITH-CONSTANT "*" (op-code "MulK"))
(put! QE-WITH-CONSTANT "%" (op-code "ModK"))

; A comparison: its register op, its op with an immediate right, with an immediate left, and
; whether its register form swaps its operands.
(put! QE-COMPARE "<" (list (op-code "Jlt") (op-code "JltI") (op-code "JgtI") #f))
(put! QE-COMPARE "<=" (list (op-code "Jle") (op-code "JleI") (op-code "JgeI") #f))
(put! QE-COMPARE ">" (list (op-code "Jlt") (op-code "JgtI") (op-code "JltI") #t))
(put! QE-COMPARE ">=" (list (op-code "Jle") (op-code "JgeI") (op-code "JleI") #t))
(put! QE-COMPARE "=" (list (op-code "Jeq") (op-code "JeqI") (op-code "JeqI") #f))

; ---- the chunk ----

; The chunk `forms` (a Block node of expanded forms) as the prototype of a vararg function of no
; parameters named `name`; its handle.
(define (qe-compile forms name)
  (let ((items (qe-from forms 1)))
    (set! QE-DEBUG (qe-lines-items items))
    (set! QE-SOURCE (if QE-DEBUG name ""))
    (set! QE-BOUND (table))
    (qe-count-items items QE-BOUND)
    (set! QE-SHADOW (table))
    (set! QE-PENDING-ME #f)
    (set! QE-F #f)
    (qe-function name (table) #t items)))

; Whether a form, or a form inside one, is an `(at LINE e)`.
(define (qe-lines-items xs)
  (let ((i 1) (hit #f))
    (while (and (not hit) (<= i (len xs)))
      (let ((f (get xs i)))
        (if (or (and (qe-head? f "at") (= (len f) 3) (qe-int? (get f 2)))
                (and (qe-node? f) (qe-lines-items f)))
            (set! hit #t)))
      (set! i (+ i 1)))
    hit))

; How often the forms bind each name: `set!`, `define` and `letrec*` (`once.rs`).
(define (qe-count-items xs counts)
  (let ((i 1))
    (while (<= i (len xs))
      (qe-count-form (get xs i) counts)
      (set! i (+ i 1)))))
(define (qe-count-form x counts)
  (if (qe-node? x)
      (do (cond ((and (or (qe-head? x "set!") (qe-head? x "define")) (>= (len x) 2))
                 (qe-bump (get x 2) counts))
                ((and (qe-head? x "letrec*") (>= (len x) 2) (qe-node? (get x 2)))
                 (let ((bs (get x 2)) (i 1))
                   (while (<= i (len bs))
                     (let ((b (get bs i)))
                       (if (and (qe-node? b) (> (len b) 0)) (qe-bump (get b 1) counts)))
                     (set! i (+ i 1))))))
          (qe-count-items x counts))))
(define (qe-bump target counts)
  (let ((name (if (qe-node? target) (get target 1) target)))
    (if (qe-sym? name)
        (put! counts name (+ (or (get counts name) 0) 1)))))

; The entry: the program is the QuenchCode compiler, `(qe-compile forms name)`.
qe-compile
