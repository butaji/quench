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

; ---- nodes ----

(define (lc-kid n i) (get n (+ i 2)))
(define (lc-count n) (- (len n) 2))
(define (lc-int? n) (= (get n 1) "int"))
(define (lc-imm? n)
  (and (= (get n 1) "int") (>= (get n 3) LC-IMM-MIN) (<= (get n 3) LC-IMM-MAX)))
(define (lc-number? n) (or (= (get n 1) "int") (= (get n 1) "float")))
(define (lc-multi? n) (or (= (get n 1) "call") (= (get n 1) "method") (= (get n 1) "vararg")))

; ---- the function being compiled ----

(define lc-f nil)
(define lc-p nil)

(define (lc-error line msg) (fail (.. (get lc-f "chunk") ":" line ": " msg)))

(define (lc-open-func name nparams vararg chunk)
  (let ((f (table)))
    (put! f "p" (proto-new name nparams vararg chunk))
    (put! f "outer" lc-f)
    (put! f "chunk" chunk)
    (put! f "vararg" vararg)
    (put! f "vars" (table))
    (put! f "nvars" 0)
    (put! f "upnames" (table))
    (put! f "nup" 0)
    (put! f "free" 0)
    (put! f "regs" 0)
    (put! f "sites" 0)
    (put! f "bl" nil)
    (put! f "gotos" (table))
    (put! f "ngotos" 0)
    (put! f "labels" (table))
    (put! f "nlabels" 0)
    (set! lc-f f)
    (set! lc-p (get f "p"))
    f))

(define (lc-close-func)
  (let ((f lc-f))
    (finish lc-p (get f "regs") (get f "sites"))
    (set! lc-f (get f "outer"))
    (set! lc-p (and lc-f (get lc-f "p")))
    (get f "p")))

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

(define (lc-mark) (get lc-f "free"))
(define (lc-restore m) (put! lc-f "free" m))
(define (lc-reserve n)
  (let ((r (get lc-f "free")) (top (+ r n)))
    (if (> top LC-MAX-REGS) (lc-error 0 "function or expression needs too many registers"))
    (if (> top (get lc-f "regs")) (put! lc-f "regs" top))
    (put! lc-f "free" top)
    r))
(define (lc-temp) (lc-reserve 1))
; Sets the first free register to t, which the frame must have room below.
(define (lc-set-top t)
  (if (> t (get lc-f "regs")) (put! lc-f "regs" t))
  (put! lc-f "free" t))
; Whether r is the top temporary (not a local): a value built at a base may be built right there.
(define (lc-top? r) (and (= (+ r 1) (get lc-f "free")) (>= r (lc-level (get lc-f "nvars")))))
(define (lc-site)
  (let ((s (get lc-f "sites")))
    (put! lc-f "sites" (+ s 1))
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
  (let ((v (table)) (n (+ (get lc-f "nvars") 1)))
    (put! v "name" name)
    (put! v "reg" reg)
    (put! v "attr" attr)
    (put! v "up" #f)
    (put! (get lc-f "vars") n v)
    (put! lc-f "nvars" n)
    v))

(define (lc-local-of f name)
  (let ((vars (get f "vars")) (i (get f "nvars")) (hit nil))
    (while (and (> i 0) (not hit))
      (if (= (get (get vars i) "name") name) (set! hit (get vars i)))
      (set! i (- i 1)))
    hit))

(define (lc-up-index f name)
  (let ((ups (get f "upnames")) (i 1) (n (get f "nup")) (hit nil))
    (while (and (<= i n) (not hit))
      (if (= (get (get ups i) "name") name) (set! hit (- i 1)))
      (set! i (+ i 1)))
    hit))

; An upvalue of f for the variable `v` of the enclosing function (`in-stack`: v is its register,
; else its upvalue index); `var` is the local it names, kept for const checks.
(define (lc-capture f name in-stack index var)
  (let ((n (+ (get f "nup") 1)) (u (table)))
    (put! u "name" name)
    (put! u "var" var)
    (put! (get f "upnames") n u)
    (put! f "nup" n)
    (+ LC-UPVAL (upval (get f "p") in-stack index))))

(define (lc-find f name)
  (let ((l (lc-local-of f name)) (u (lc-up-index f name)) (outer (get f "outer")))
    (cond (l (if (not (= f lc-f)) (put! l "up" #t)) (get l "reg"))
          (u (+ LC-UPVAL u))
          ((not outer) LC-GLOBAL)
          (else (let ((v (lc-find outer name)))
                  (cond ((= v LC-GLOBAL) LC-GLOBAL)
                        ((< v LC-UPVAL) (lc-capture f name #t v (lc-local-of outer name)))
                        (else (lc-capture f name #f (- v LC-UPVAL) (lc-var-of outer (- v LC-UPVAL))))))))))

; The local an upvalue index of f names.
(define (lc-var-of f i) (get (get (get f "upnames") (+ i 1)) "var"))

(define (lc-resolve name) (lc-find lc-f name))
(define (lc-local? v) (and (>= v 0) (< v LC-UPVAL)))

; The local `name` resolves to, through upvalues: what a const check reads.
(define (lc-var-named name v)
  (cond ((lc-local? v) (lc-local-of lc-f name))
        ((= v LC-GLOBAL) nil)
        (else (lc-var-of lc-f (- v LC-UPVAL)))))

; ---- blocks: {outer, nvars, loop, upval, first-goto, first-label} ----

(define (lc-enter-block loop)
  (let ((b (table)))
    (put! b "outer" (get lc-f "bl"))
    (put! b "nvars" (get lc-f "nvars"))
    (put! b "loop" loop)
    (put! b "first-goto" (+ (get lc-f "ngotos") 1))
    (put! b "first-label" (+ (get lc-f "nlabels") 1))
    (put! lc-f "bl" b)
    b))

; The register level of the first `n` locals: the next register after them.
(define (lc-level n) (if (= n 0) 0 (+ (get (get (get lc-f "vars") n) "reg") 1)))

; Whether a local declared in block b was captured: its exit must close upvalues.
(define (lc-block-captured b)
  (let ((vars (get lc-f "vars")) (i (+ (get b "nvars") 1)) (n (get lc-f "nvars")) (up #f))
    (while (<= i n)
      (if (get (get vars i) "up") (set! up #t))
      (set! i (+ i 1)))
    up))

(define (lc-leave-block)
  (let ((b (get lc-f "bl")) (up (lc-block-captured b)) (level (lc-level (get b "nvars")))
        (closed (and (get b "loop") (lc-create-label "break" 0 (get lc-f "nvars")))))
    (if (and up (not closed) (get b "outer")) (emit lc-p "Close" level 0 0 0))
    (put! lc-f "nvars" (get b "nvars"))
    (lc-restore level)
    (put! lc-f "nlabels" (- (get b "first-label") 1))
    (lc-gotos-out b up)
    (put! lc-f "bl" (get b "outer"))
    (if (and (not (get b "outer")) (>= (get lc-f "ngotos") (get b "first-goto")))
        (lc-undefined-goto (get (get lc-f "gotos") (get b "first-goto"))))))

; ---- gotos and labels, as lparser.c: a goto is {name, line, pc, nvars, close}, pending until
; a label of its block or an enclosing one resolves it; `break` is a goto to the loop's "break"
; label. A goto leaving a block whose locals were captured needs a Close where it lands. ----

(define (lc-record list-key count-key r)
  (let ((n (+ (get lc-f count-key) 1)))
    (put! (get lc-f list-key) n r)
    (put! lc-f count-key n)
    r))

(define (lc-find-label name)
  (let ((labels (get lc-f "labels")) (i (get lc-f "nlabels")) (hit nil))
    (while (and (> i 0) (not hit))
      (if (= (get (get labels i) "name") name) (set! hit (get labels i)))
      (set! i (- i 1)))
    hit))

(define (lc-goto name line)
  (let ((lb (lc-find-label name)))
    (if lb
        (let ((level (lc-level (get lb "nvars"))))
          (if (> (lc-level (get lc-f "nvars")) level) (emit lc-p "Close" level 0 0 0))
          (lc-patch (lc-jump) (get lb "pc")))
        (let ((g (table)))
          (put! g "name" name)
          (put! g "line" line)
          (put! g "pc" (lc-jump))
          (put! g "nvars" (get lc-f "nvars"))
          (put! g "close" #f)
          (lc-record "gotos" "ngotos" g)))))

; A label `name` here; `last`: only labels follow it in its block, so it is out of the scope
; of the block's locals.
(define (lc-label name line last)
  (let ((dup (lc-find-label name)))
    (if dup (lc-error line (.. "label '" name "' already defined on line " (get dup "line"))))
    (lc-create-label name line (if last (get (get lc-f "bl") "nvars") (get lc-f "nvars")))))

; Whether resolving the pending gotos emitted a Close.
(define (lc-create-label name line nvars)
  (let ((l (table)))
    (put! l "name" name)
    (put! l "line" line)
    (put! l "pc" (lc-pc))
    (put! l "nvars" nvars)
    (lc-record "labels" "nlabels" l)
    (if (lc-solve-gotos l)
        (do (emit lc-p "Close" (lc-level (get lc-f "nvars")) 0 0 0) #t)
        #f)))

; Patches the block's pending gotos to label l and drops them; whether one needs a Close.
(define (lc-solve-gotos l)
  (let ((gotos (get lc-f "gotos")) (i (get (get lc-f "bl") "first-goto")) (keep (- i 1)) (close #f))
    (while (<= i (get lc-f "ngotos"))
      (let ((g (get gotos i)))
        (if (= (get g "name") (get l "name"))
            (do (lc-check-scope g l)
                (if (get g "close") (set! close #t))
                (lc-patch (get g "pc") (get l "pc")))
            (do (set! keep (+ keep 1))
                (put! gotos keep g))))
      (set! i (+ i 1)))
    (put! lc-f "ngotos" keep)
    close))

(define (lc-check-scope g l)
  (if (< (get g "nvars") (get l "nvars"))
      (lc-error (get g "line")
                (.. "<goto " (get g "name") "> at line " (get g "line") " jumps into the scope of local '"
                    (get (get (get lc-f "vars") (+ (get g "nvars") 1)) "name") "'"))))

; Leaving block b: its pending gotos now leave its locals too.
(define (lc-gotos-out b up)
  (let ((gotos (get lc-f "gotos")) (i (get b "first-goto")) (level (lc-level (get b "nvars"))))
    (while (<= i (get lc-f "ngotos"))
      (let ((g (get gotos i)))
        (if (and up (> (lc-level (get g "nvars")) level)) (put! g "close" #t))
        (put! g "nvars" (get b "nvars")))
      (set! i (+ i 1)))))

(define (lc-undefined-goto g)
  (if (= (get g "name") "break")
      (lc-error (get g "line") (.. "break outside loop at line " (get g "line")))
      (lc-error (get g "line") (.. "no visible label '" (get g "name") "' for <goto> at line " (get g "line")))))
