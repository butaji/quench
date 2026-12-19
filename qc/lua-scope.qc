;; legacy: mutates
; lua-scope.qc: the Lua compiler's state (the first of lua-scope.qc, lua-expr.qc, lua.qc, loaded
; in that order). It compiles the Lua AST (tree.rs) as VM data, where a node is the array table
; {tag, line, kids...}, to prototypes through the compiler primitives, as lcode.c/lparser.c do:
; locals sit at the bottom of the frame in declaration order, temporaries above them.
;
; Every global here is hyphenated, so no Lua program can name (and clobber) it.
; A resolved name is a register (>= 0, a local), LC-UPVAL + index (an upvalue) or LC-GLOBAL.

(define LC-GLOBAL -1)
(define LC-UPVAL 256)
(define LC-MAX-REGS 255)
(define LC-IMM-MIN -32768)
(define LC-IMM-MAX 32767)
; Items stored per SetList, as Lua's LFIELDS_PER_FLUSH.
(define LC-FLUSH 50)
; A call's result count: every result (setting the top), or none because it is a tail call.
(define LC-OPEN -1)
(define LC-TAIL -2)

; ---- records: array tables with a slot per field, the slots named here ----

; the function being compiled: its prototype, enclosing function, chunk name, vararg flag,
; locals and their count, upvalues and their count, free register, frame size, sites, block,
; pending gotos, labels
(define LC-F-P 1)
(define LC-F-OUTER 2)
(define LC-F-CHUNK 3)
(define LC-F-VARARG 4)
(define LC-F-VARS 5)
(define LC-F-NVARS 6)
(define LC-F-UPNAMES 7)
(define LC-F-NUP 8)
(define LC-F-FREE 9)
(define LC-F-REGS 10)
(define LC-F-SITES 11)
(define LC-F-BL 12)
(define LC-F-GOTOS 13)
(define LC-F-NGOTOS 14)
(define LC-F-LABELS 15)
(define LC-F-NLABELS 16)
; a local: its name, register, attribute and whether a closure captured it
(define LC-V-NAME 1)
(define LC-V-REG 2)
(define LC-V-ATTR 3)
(define LC-V-UP 4)
; an upvalue: its name and the local it names
(define LC-U-NAME 1)
(define LC-U-VAR 2)
; a block: the enclosing one, locals before it, whether it is a loop, its first goto and label
(define LC-B-OUTER 1)
(define LC-B-NVARS 2)
(define LC-B-LOOP 3)
(define LC-B-FIRST-GOTO 4)
(define LC-B-FIRST-LABEL 5)
; a goto or a label: name, line, pc, locals in scope and (a goto) whether it needs a Close
(define LC-G-NAME 1)
(define LC-G-LINE 2)
(define LC-G-PC 3)
(define LC-G-NVARS 4)
(define LC-G-CLOSE 5)

; ---- nodes ----

(define (lc-kid n i) (get n (+ i 2)))
(define (lc-count n) (- (len n) 2))
(define (lc-int? n) (= (get n 1) "int"))
(define (lc-imm? n)
  (and (= (get n 1) "int") (>= (get n 3) LC-IMM-MIN) (<= (get n 3) LC-IMM-MAX)))
(define (lc-number? n) (or (= (get n 1) "int") (= (get n 1) "float")))
(define (lc-multi? n) (or (= (get n 1) "call") (= (get n 1) "method") (= (get n 1) "vararg")))

; ---- the function being compiled ----

(define lc-f #f)
(define lc-p nil)

(define (lc-error line msg) (fail (.. (get lc-f LC-F-CHUNK) ":" line ": " msg)))

(define (lc-open-func name nparams vararg chunk)
  (let ((f (list (proto-new name nparams vararg chunk) lc-f chunk vararg (table) 0 (table) 0 0 0 0 #f (table) 0 (table) 0)))
    (set! lc-f f)
    (set! lc-p (get f LC-F-P))
    f))

(define (lc-close-func)
  (let ((f lc-f))
    (finish lc-p (get f LC-F-REGS) (get f LC-F-SITES))
    (set! lc-f (get f LC-F-OUTER))
    (set! lc-p (and lc-f (get lc-f LC-F-P)))
    (get f LC-F-P)))

; ---- source lines: each statement and expression sets the line of what it emits; a nested
; expression restores its parent's line when it is done ----

(define lc-line 0)
(define (lc-set-line-value n) (set! lc-line n) (set-line lc-p n))
(define (lc-set-line n) (lc-set-line-value (get n 2)))

; ---- operand descriptions: what an error names for an operand, as Lua's varinfo does. Slots
; are the vm's (slot OBJECT: the indexed or left operand; SECOND: the right; CALLEE: the function) ----

(define LC-SLOT-OBJECT 0)
(define LC-SLOT-SECOND 1)
(define LC-SLOT-CALLEE 2)

; The description of expression e as a list (kind name), or nil when it has none.
(define (lc-info e)
  (cond ((not e) nil)
        ((= (get e 1) "name")
         (let ((v (lc-resolve (get e 3))))
           (list (cond ((= v LC-GLOBAL) "global") ((lc-local? v) "local") (else "upvalue")) (get e 3))))
        ((and (= (get e 1) "index") (= (get (get e 4) 1) "str")) (list "field" (get (get e 4) 3)))
        (else nil)))

; Records the description of operand slot of the instruction at pc, when it has one; pc is the
; instruction's.
(define (lc-note pc slot info)
  (if info (note lc-p pc slot (get info 1) (get info 2)))
  pc)

; ---- registers ----

(define (lc-mark) (get lc-f LC-F-FREE))
(define (lc-restore m) (put! lc-f LC-F-FREE m))
(define (lc-reserve n)
  (let ((r (get lc-f LC-F-FREE)) (top (+ r n)))
    (if (> top LC-MAX-REGS) (lc-error 0 "function or expression needs too many registers"))
    (if (> top (get lc-f LC-F-REGS)) (put! lc-f LC-F-REGS top))
    (put! lc-f LC-F-FREE top)
    r))
(define (lc-temp) (lc-reserve 1))
; Sets the first free register to t, which the frame must have room below.
(define (lc-set-top t)
  (if (> t (get lc-f LC-F-REGS)) (put! lc-f LC-F-REGS t))
  (put! lc-f LC-F-FREE t))
; Whether r is the top temporary (not a local): a value built at a base may be built right there.
(define (lc-top? r) (and (= (+ r 1) (get lc-f LC-F-FREE)) (>= r (lc-level (get lc-f LC-F-NVARS)))))
(define (lc-site)
  (let ((s (get lc-f LC-F-SITES)))
    (put! lc-f LC-F-SITES (+ s 1))
    s))
(define (lc-const v) (const lc-p v))
(define (lc-pc) (proto-pc lc-p))

; ---- jumps: a jump list is an array table of pcs ----

(define (lc-jump) (emit lc-p "Jmp" 0 0 0 0))
(define (lc-patch pc target) (patch-d lc-p pc (- target (+ pc 1))))
(define (lc-patch-all js target)
  (let ((i 1))
    (while (<= i (len js))
      (lc-patch (get js i) target)
      (set! i (+ i 1)))))
(define (lc-land js) (lc-patch-all js (lc-pc)))
(define (lc-push js pc) (put! js (+ (len js) 1) pc) js)
(define (lc-append out js)
  (let ((i 1))
    (while (<= i (len js))
      (lc-push out (get js i))
      (set! i (+ i 1)))
    out))

; ---- locals: a var is {name, reg, attr, up}; `up` once a closure captures it ----

(define (lc-declare name reg attr)
  (let ((v (list name reg (or attr #f) #f)) (n (+ (get lc-f LC-F-NVARS) 1)))
    (put! (get lc-f LC-F-VARS) n v)
    (put! lc-f LC-F-NVARS n)
    v))

(define (lc-local-of f name)
  (let ((vars (get f LC-F-VARS)) (i (get f LC-F-NVARS)) (hit nil))
    (while (and (> i 0) (not hit))
      (if (= (get (get vars i) LC-V-NAME) name) (set! hit (get vars i)))
      (set! i (- i 1)))
    hit))

(define (lc-up-index f name)
  (let ((ups (get f LC-F-UPNAMES)) (i 1) (n (get f LC-F-NUP)) (hit nil))
    (while (and (<= i n) (not hit))
      (if (= (get (get ups i) LC-U-NAME) name) (set! hit (- i 1)))
      (set! i (+ i 1)))
    hit))

; An upvalue of f for the variable `v` of the enclosing function (`in-stack`: v is its register,
; else its upvalue index); `var` is the local it names, kept for const checks.
(define (lc-capture f name in-stack index var)
  (let ((n (+ (get f LC-F-NUP) 1)))
    (put! (get f LC-F-UPNAMES) n (list name var))
    (put! f LC-F-NUP n)
    (+ LC-UPVAL (upval (get f LC-F-P) in-stack index))))

(define (lc-find f name)
  (let ((l (lc-local-of f name)) (u (lc-up-index f name)) (outer (get f LC-F-OUTER)))
    (cond (l (if (not (= f lc-f)) (put! l LC-V-UP #t)) (get l LC-V-REG))
          (u (+ LC-UPVAL u))
          ((not outer) LC-GLOBAL)
          (else (let ((v (lc-find outer name)))
                  (cond ((= v LC-GLOBAL) LC-GLOBAL)
                        ((< v LC-UPVAL) (lc-capture f name #t v (lc-local-of outer name)))
                        (else (lc-capture f name #f (- v LC-UPVAL) (lc-var-of outer (- v LC-UPVAL))))))))))

; The local an upvalue index of f names.
(define (lc-var-of f i) (get (get (get f LC-F-UPNAMES) (+ i 1)) LC-U-VAR))

(define (lc-resolve name) (lc-find lc-f name))
(define (lc-local? v) (and (>= v 0) (< v LC-UPVAL)))

; The local `name` resolves to, through upvalues: what a const check reads.
(define (lc-var-named name v)
  (cond ((lc-local? v) (lc-local-of lc-f name))
        ((= v LC-GLOBAL) nil)
        (else (lc-var-of lc-f (- v LC-UPVAL)))))

; ---- blocks: {outer, nvars, loop, upval, first-goto, first-label} ----

(define (lc-enter-block loop)
  (let ((b (list (get lc-f LC-F-BL) (get lc-f LC-F-NVARS) loop (+ (get lc-f LC-F-NGOTOS) 1) (+ (get lc-f LC-F-NLABELS) 1))))
    (put! lc-f LC-F-BL b)
    b))

; The register level of the first `n` locals: the next register after them.
(define (lc-level n) (if (= n 0) 0 (+ (get (get (get lc-f LC-F-VARS) n) LC-V-REG) 1)))

; Whether a local declared in block b was captured: its exit must close upvalues.
(define (lc-block-captured b)
  (let ((vars (get lc-f LC-F-VARS)) (i (+ (get b LC-B-NVARS) 1)) (n (get lc-f LC-F-NVARS)) (up #f))
    (while (<= i n)
      (if (get (get vars i) LC-V-UP) (set! up #t))
      (set! i (+ i 1)))
    up))

(define (lc-leave-block)
  (let ((b (get lc-f LC-F-BL)) (up (lc-block-captured b)) (level (lc-level (get b LC-B-NVARS)))
        (closed (and (get b LC-B-LOOP) (lc-create-label "break" 0 (get lc-f LC-F-NVARS)))))
    (if (and up (not closed) (get b LC-B-OUTER)) (emit lc-p "Close" level 0 0 0))
    (put! lc-f LC-F-NVARS (get b LC-B-NVARS))
    (lc-restore level)
    (put! lc-f LC-F-NLABELS (- (get b LC-B-FIRST-LABEL) 1))
    (lc-gotos-out b up)
    (put! lc-f LC-F-BL (get b LC-B-OUTER))
    (if (and (not (get b LC-B-OUTER)) (>= (get lc-f LC-F-NGOTOS) (get b LC-B-FIRST-GOTO)))
        (lc-undefined-goto (get (get lc-f LC-F-GOTOS) (get b LC-B-FIRST-GOTO))))))

; ---- gotos and labels, as lparser.c: a goto is {name, line, pc, nvars, close}, pending until
; a label of its block or an enclosing one resolves it; `break` is a goto to the loop's "break"
; label. A goto leaving a block whose locals were captured needs a Close where it lands. ----

(define (lc-record list-slot count-slot r)
  (let ((n (+ (get lc-f count-slot) 1)))
    (put! (get lc-f list-slot) n r)
    (put! lc-f count-slot n)
    r))

(define (lc-find-label name)
  (let ((labels (get lc-f LC-F-LABELS)) (i (get lc-f LC-F-NLABELS)) (hit nil))
    (while (and (> i 0) (not hit))
      (if (= (get (get labels i) LC-G-NAME) name) (set! hit (get labels i)))
      (set! i (- i 1)))
    hit))

(define (lc-goto name line)
  (let ((lb (lc-find-label name)))
    (if lb
        (let ((level (lc-level (get lb LC-G-NVARS))))
          (if (> (lc-level (get lc-f LC-F-NVARS)) level) (emit lc-p "Close" level 0 0 0))
          (lc-patch (lc-jump) (get lb LC-G-PC)))
        (lc-record LC-F-GOTOS LC-F-NGOTOS (list name line (lc-jump) (get lc-f LC-F-NVARS) #f)))))

; A label `name` here; `last`: only labels follow it in its block, so it is out of the scope
; of the block's locals.
(define (lc-label name line last)
  (let ((dup (lc-find-label name)))
    (if dup (lc-error line (.. "label '" name "' already defined on line " (get dup LC-G-LINE))))
    (lc-create-label name line (if last (get (get lc-f LC-F-BL) LC-B-NVARS) (get lc-f LC-F-NVARS)))))

; Whether resolving the pending gotos emitted a Close.
(define (lc-create-label name line nvars)
  (let ((l (lc-record LC-F-LABELS LC-F-NLABELS (list name line (lc-pc) nvars))))
    (if (lc-solve-gotos l)
        (do (emit lc-p "Close" (lc-level (get lc-f LC-F-NVARS)) 0 0 0) #t)
        #f)))

; Patches the block's pending gotos to label l and drops them; whether one needs a Close.
(define (lc-solve-gotos l)
  (let ((gotos (get lc-f LC-F-GOTOS)) (i (get (get lc-f LC-F-BL) LC-B-FIRST-GOTO)) (keep (- i 1)) (close #f))
    (while (<= i (get lc-f LC-F-NGOTOS))
      (let ((g (get gotos i)))
        (if (= (get g LC-G-NAME) (get l LC-G-NAME))
            (do (lc-check-scope g l)
                (if (get g LC-G-CLOSE) (set! close #t))
                (lc-patch (get g LC-G-PC) (get l LC-G-PC)))
            (do (set! keep (+ keep 1))
                (put! gotos keep g))))
      (set! i (+ i 1)))
    (put! lc-f LC-F-NGOTOS keep)
    close))

(define (lc-check-scope g l)
  (if (< (get g LC-G-NVARS) (get l LC-G-NVARS))
      (lc-error (get g LC-G-LINE)
                (.. "<goto " (get g LC-G-NAME) "> at line " (get g LC-G-LINE) " jumps into the scope of local '"
                    (get (get (get lc-f LC-F-VARS) (+ (get g LC-G-NVARS) 1)) LC-V-NAME) "'"))))

; Leaving block b: its pending gotos now leave its locals too.
(define (lc-gotos-out b up)
  (let ((gotos (get lc-f LC-F-GOTOS)) (i (get b LC-B-FIRST-GOTO)) (level (lc-level (get b LC-B-NVARS))))
    (while (<= i (get lc-f LC-F-NGOTOS))
      (let ((g (get gotos i)))
        (if (and up (> (lc-level (get g LC-G-NVARS)) level)) (put! g LC-G-CLOSE #t))
        (put! g LC-G-NVARS (get b LC-B-NVARS)))
      (set! i (+ i 1)))))

(define (lc-undefined-goto g)
  (if (= (get g LC-G-NAME) "break")
      (lc-error (get g LC-G-LINE) (.. "break outside loop at line " (get g LC-G-LINE)))
      (lc-error (get g LC-G-LINE) (.. "no visible label '" (get g LC-G-NAME) "' for <goto> at line " (get g LC-G-LINE)))))
