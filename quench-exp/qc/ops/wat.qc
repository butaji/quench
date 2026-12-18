; wat.qc: the op Blocks (prims.qc and the op files) lowered to one WebAssembly text module, the
; form every printer of an op consumes (QuenchCode's core is WAT). Entry: (wat-ops forms layout),
; `forms` the ops' sources read as data, `layout` the cell layout (vm/wat.rs, its one home until
; the instruction set moves to QuenchCode).
;
; Each op and variant is a function of type $handler (vm, pc, base) -> status; each (rt B...) a
; cold function of the same type it tail-calls. One rule per form:
;   (seq B...)      the Blocks in order          (if G T [E]) / (or G E)  a guard's if/else
;   (rt B...)       return_call of a cold function
;   (prim P ...)    a call of import $P, by kind (the import's module):
;     val -> i64    test -> i32    act, sync -> nothing    try-act -> i32 code
;     opt, try, frame -> (i32 code, i64 w0, i64 w1): a Rust Option / Result, codes from `layout`
;     refine          a guard on a temporary that already holds such a triple (no call)
;   end prims       goto / enter: return_call_indirect through $cells; done: return the status.
; An error code throws $lua_error (a trusted printer returns the error status there); the resume
; point is saved (import $save) before a path's first try, try-act or sync. Leaves are loads from
; the cell (pc) and the frame (base); a Rust path (Arith::Add) is an imported constant global; a
; temporary (t N) is the locals $tN (w0), $tN_1 (w1) and $tN_c (code). Every operand is an i64.

(edge
; ---- the program: prims, named Blocks and each op's Block, instantiated ----

(define (wat-index-of xs x)
  (let ((at nil) (i 1))
    (while (and (not at) (<= i (len xs)))
      (if (= (get xs i) x) (set! at i))
      (set! i (+ i 1)))
    at))

; `b` with each parameter name replaced by its argument.
(define (wat-bind b params args)
  (cond ((= (kind b) "table")
         (let ((out (list)))
           (for (i 1 (len b)) (put! out i (wat-bind (get b i) params args)))
           out))
        ((= (kind b) "string") (let ((n (wat-index-of params b))) (if n (get args n) b)))
        (else b)))

; `x` before the items of `xs`, a new list.
(define (wat-cons x xs)
  (let ((out (list x)))
    (for (i 1 (len xs)) (put! out (+ i 1) (get xs i)))
    out))

(define (wat-tail xs from)
  (let ((out (list)))
    (for (i from (len xs)) (put! out (+ (- i from) 1) (get xs i)))
    out))

; `b` with every (call NAME ARG...) replaced by the named Block, bound.
(define (wat-inline P b)
  (if (not (= (kind b) "table"))
      b
      (let ((items (list)))
        (for (i 1 (len b)) (put! items i (wat-inline P (get b i))))
        (if (= (get items 1) "call")
            (let ((def (get (get P "blocks") (get items 2))))
              (if (not def) (fail (.. "wat: no block " (get items 2))))
              (wat-inline P (wat-bind (get def 2) (get def 1) (wat-tail items 3))))
            items))))

(define (wat-defop P f)
  (let ((sig (get f 2)) (ops (get P "ops")))
    (if (= (len f) 3)
        (put! ops (+ (len ops) 1) (list (get sig 1) (wat-inline P (get f 3))))
        (for (r 4 (len f))
          (let ((row (get f r)))
            (put! ops (+ (len ops) 1)
                  (list (get row 1) (wat-inline P (wat-bind (get f 3) (wat-tail sig 2) (wat-tail row 2))))))))))

; The definitions first, then the ops over them (a Block may name one defined later).
(define (wat-read forms)
  (let ((P (table)))
    (put! P "prims" (table)) (put! P "blocks" (table)) (put! P "ops" (list))
    (for (i 1 (len forms))
      (let ((f (get forms i)))
        (cond ((= (get f 1) "defprim") (put! (get P "prims") (get f 2) (get f 3)))
              ((= (get f 1) "defblock") (put! (get P "blocks") (get (get f 2) 1) (list (wat-tail (get f 2) 2) (get f 3)))))))
    (for (i 1 (len forms))
      (if (= (get (get forms i) 1) "defop") (wat-defop P (get forms i))))
    P))

; ---- one handler's context: the op's cell words and the imports its prims need ----

(define (wat-uses? b leaf)
  (and (= (kind b) "table")
       (or (and (= (get b 1) leaf) (= (len b) 2) (= (kind (get b 2)) "string"))
           (let ((found #f))
             (for (i 1 (len b)) (if (wat-uses? (get b i) leaf) (set! found #t)))
             found))))

(define (wat-flag b) (if b 1 0))

; The op's cell: its constant's word, and its words (the next cell's offset).
(define (wat-cell C body)
  (let ((L (get C "layout")) (jumps (wat-flag (wat-uses? body "j"))))
    (put! C "konst" (+ (get L "head") jumps))
    (put! C "words" (+ (+ (get C "konst") (wat-flag (wat-uses? body "k")))
                       (* (wat-flag (wat-uses? body "s")) (get L "site-words"))))))

(define (wat-kind C name)
  (let ((k (get (get C "prims") name)))
    (if (not k) (fail (.. "wat: " (get C "op") ": no prim " name)))
    k))

(define (wat-repeat s n)
  (let ((out ""))
    (for (i 1 n) (set! out (.. out s)))
    out))

(define RESULTS '(("val" "(result i64)") ("test" "(result i32)") ("try-act" "(result i32)")
                  ("opt" "(result i32 i64 i64)") ("try" "(result i32 i64 i64)") ("frame" "(result i32 i64 i64)")))

(define (wat-result kind)
  (let ((r ""))
    (for (i 1 (len RESULTS)) (if (= (get (get RESULTS i) 1) kind) (set! r (get (get RESULTS i) 2))))
    r))

; Appends `decl` to the module's list `what` the first time `key` is declared; the same key
; declared otherwise is an error (a prim used with two arities).
(define (wat-declare! C what key decl)
  (let ((seen (get C (.. what "-seen"))) (order (get C what)))
    (cond ((not (get seen key)) (put! seen key decl) (put! order (+ (len order) 1) decl))
          ((not (= (get seen key) decl)) (fail (.. "wat: " key " declared two ways"))))))

(define (wat-import! C name arity)
  (let ((kind (wat-kind C name)))
    (wat-declare! C "imports" name
                  (.. "(import \"" kind "\" \"" name "\" (func $" name " (param" (wat-repeat " i64" arity) ") " (wat-result kind) "))"))))

(define (wat-global! C path)
  (wat-declare! C "globals" path (.. "(import \"const\" \"" path "\" (global $" path " i64))")))

; ---- leaves and operands ----

(define (wat-get name) (.. "(local.get $" name ")"))

(define LOADS '((1 "i64.load8") (2 "i64.load16")))

; Field `f` of the instruction word, unsigned or signed, plus OFF.
(define (wat-field C leaf signed)
  (let ((at (get (get C "layout") (get leaf 2))) (load nil))
    (for (i 1 (len LOADS)) (if (= (get (get LOADS i) 1) (get at 2)) (set! load (get (get LOADS i) 2))))
    (let ((read (.. "(" load (if signed "_s" "_u") " offset=" (get at 1) " " (wat-get "pc") ")")))
      (if (> (len leaf) 2) (.. "(i64.add " read " (i64.const " (get leaf 3) "))") read))))

(define (wat-word C n) (* n (get (get C "layout") "word")))

(define (wat-reg-addr C leaf)
  (.. "(i64.add " (wat-get "base") " (i64.shl " (wat-field C (list (get leaf 1) (get leaf 2)) #f) " (i64.const "
      (get (get C "layout") "word-shift") ")))"))

(define (wat-reg-off C leaf) (if (> (len leaf) 2) (wat-word C (get leaf 3)) 0))

(define (wat-cell-word C n) (.. "(i64.load offset=" (wat-word C n) " " (wat-get "pc") ")"))

(define (wat-cell-addr C n) (.. "(i64.add " (wat-get "pc") " (i64.const " (wat-word C n) "))"))

(define (wat-temp n) (.. "t" n))

; A leaf (KIND X ...) as an i64.
(define (wat-leaf C leaf)
  (let ((h (get leaf 1)) (L (get C "layout")))
    (cond ((= h "r") (.. "(i64.load offset=" (wat-reg-off C leaf) " " (wat-reg-addr C leaf) ")"))
          ((= h "p") (.. "(i64.add " (wat-reg-addr C leaf) " (i64.const " (wat-reg-off C leaf) "))"))
          ((= h "k") (wat-cell-word C (get C "konst")))
          ((= h "j") (wat-cell-word C (get L "target")))
          ((= h "s") (wat-cell-addr C (get L "site")))
          ((= h "n") (wat-field C leaf #f))
          ((= h "i") (.. "(i64.or (i64.and " (wat-field C leaf #t) " (i64.const " (get L "payload-mask")
                         ")) (i64.const " (get L "int-bits") "))"))
          ((= h "t") (wat-get (wat-temp (get leaf 2))))
          (else (fail (.. "wat: " (get C "op") ": unknown leaf " h))))))

(define (wat-atom C a)
  (cond ((= (kind a) "int") (.. "(i64.const " a ")"))
        ((or (= a "vm") (= a "base")) (wat-get a))
        ((= a "cell") (wat-get "pc"))
        ((= a "next") (wat-cell-addr C (get C "words")))
        ; A Rust path (Arith::Add): a constant the host supplies.
        (else (wat-global! C a) (.. "(global.get $" a ")"))))

(define (wat-operand C a)
  (cond ((not (= (kind a) "table")) (wat-atom C a))
        ((= (get a 1) "prim")
         (let ((k (wat-kind C (get a 2))) (call (wat-call C (get a 2) a 3)))
           (cond ((= k "val") call)
                 ((= k "test") (.. "(i64.extend_i32_u " call ")"))
                 (else (fail (.. "wat: " (get C "op") ": a nested prim is a value or a test"))))))
        (else (wat-leaf C a))))

; (call $NAME ARG...) of items[from..] of `form`.
(define (wat-call C name form from)
  (let ((args ""))
    (for (i from (len form)) (set! args (.. args " " (wat-operand C (get form i)))))
    (wat-import! C name (+ (- (len form) from) 1))
    (.. "(call $" name args ")")))

; ---- stores and the scratch triple ($c, $w0, $w1) a coded call leaves ----

(define (wat-set name v) (.. "(local.set $" name " " v ")"))

(define (wat-code= C code) (.. "(i32.eq " (wat-get "c") " (i32.const " (get (get C "layout") code) "))"))

; The coded call's triple into the scratch locals.
(define (wat-coded call) (.. call " (local.set $w1) (local.set $w0) (local.set $c)"))

(define (wat-throw-on-err C) (.. "(if " (wat-code= C "err") " (then (throw $lua_error)))"))

; `v` (an i64) into a destination leaf: a temporary or a register.
(define (wat-store C dst v)
  (cond ((= (get dst 1) "t") (wat-set (wat-temp (get dst 2)) v))
        ((= (get dst 1) "r") (.. "(i64.store offset=" (wat-reg-off C dst) " " (wat-reg-addr C dst) " " v ")"))
        (else (fail (.. "wat: " (get C "op") ": not a destination " (get dst 1))))))

; The scratch triple into a destination: a temporary takes all of it, a register the value.
(define (wat-store-coded C dst)
  (if (= (get dst 1) "t")
      (let ((t (wat-temp (get dst 2))))
        (.. (wat-set (.. t "_c") (wat-get "c")) (wat-set t (wat-get "w0")) (wat-set (.. t "_1") (wat-get "w1"))))
      (wat-store C dst (wat-get "w0"))))

(define (wat-save C saved) (if saved "" (.. "(call $save " (wat-get "vm") " " (wat-atom C "next") ")")))

; ---- forms: each yields (code ends saved) ----

(define (wat-flow code ends saved) (list code ends saved))

(define (wat-block C b saved proved)
  (let ((h (get b 1)))
    (cond ((= h "seq") (wat-seq C b 2 saved proved ""))
          ((= h "if") (wat-guarded C (get b 2) (get b 3) (get b 4) saved proved))
          ((= h "or") (wat-guarded C (get b 2) nil (get b 3) saved proved))
          ((= h "rt") (wat-cold C b))
          ((= h "prim") (wat-prim C b saved))
          (else (fail (.. "wat: " (get C "op") ": unknown Block form " h))))))

(define (wat-seq C b i saved proved code)
  (if (> i (len b))
      (wat-flow code #f saved)
      (let ((r (wat-block C (get b i) saved proved)))
        (cond ((not (get r 2)) (wat-seq C b (+ i 1) (get r 3) proved (.. code (get r 1))))
              ((< i (len b)) (fail (.. "wat: " (get C "op") ": a Block after the handler ended")))
              (else (wat-flow (.. code (get r 1)) #t (get r 3)))))))

(define (wat-arm C b saved proved)
  (if b (wat-block C b saved proved) (wat-flow "" #f saved)))

; A guard's test, and the code that binds its destination when it holds.
(define (wat-test C g kind)
  (cond ((= kind "test") (list "" (wat-call C (get g 2) g 3) ""))
        ((= kind "opt") (list (wat-coded (wat-call C (get g 2) g 4)) (wat-code= C "some") (wat-store-coded C (get g 3))))
        ((= kind "refine")
         (let ((from (wat-temp (get (get g 4) 2))) (to (wat-temp (get (get g 3) 2))))
           (list "" (.. "(i32.eq " (wat-get (.. from "_c")) " (i32.const " (get (get C "layout") "some") "))")
                 (.. (wat-set to (wat-get from)) (wat-set (.. to "_1") (wat-get (.. from "_1")))))))
        (else (fail (.. "wat: " (get C "op") ": not a guard " (get g 2))))))

; (if GUARD THEN ELSE): a fact is checked once on a path (law L7).
(define (wat-guarded C g then other saved proved)
  (let ((t (wat-test C g (wat-kind C (get g 2)))))
    (let ((key (.. (get t 1) (get t 2))))
      (if (wat-index-of proved key) (fail (.. "wat: " (get C "op") ": guard " key " checked twice on one path")))
      (let ((inner (wat-cons key proved)))
        (let ((tf (wat-arm C then saved inner)) (ef (wat-arm C other saved proved)))
          (wat-flow (.. (get t 1) "(if " (get t 2) " (then " (get t 3) (get tf 1) ") (else " (get ef 1) "))")
                    (and (get tf 2) (get ef 2))
                    (cond ((get tf 2) (get ef 3)) ((get ef 2) (get tf 3)) (else (and (get tf 3) (get ef 3))))))))))

; ---- prims and ends ----

(define (wat-prim C b saved)
  (let ((name (get b 2)) (k (wat-kind C (get b 2))))
    (cond ((= k "val") (wat-flow (wat-store C (get b 3) (wat-call C name b 4)) #f saved))
          ((= k "act") (wat-flow (wat-call C name b 3) #f saved))
          ((= k "sync") (wat-flow (.. (wat-save C saved) (wat-call C name b 3)) #f #t))
          ((or (= k "try") (= k "frame"))
           (wat-flow (.. (if (= k "try") (wat-save C saved) "") (wat-coded (wat-call C name b 4))
                         (wat-throw-on-err C) (wat-store-coded C (get b 3)))
                     #f #t))
          ((= k "try-act")
           (wat-flow (.. (wat-save C saved) (wat-call C name b 3) " (local.set $c) " (wat-throw-on-err C)) #f #t))
          ((= k "end") (wat-flow (wat-end C name b) #t saved))
          (else (fail (.. "wat: " (get C "op") ": guard " name " outside if"))))))

; Threading: the cell at PC runs next, its handler word an index into $cells.
(define (wat-dispatch pc base)
  (.. (wat-set "to" pc) "(return_call_indirect $cells (type $handler) " (wat-get "vm") " " (wat-get "to") " " base
      " (i32.wrap_i64 (i64.load " (wat-get "to") ")))"))

(define (wat-end C name b)
  (cond ((= name "goto") (wat-dispatch (wat-operand C (get b 3)) (wat-get "base")))
        ((= name "enter")
         (let ((t (wat-temp (get (get b 3) 2)))) (wat-dispatch (wat-get t) (wat-get (.. t "_1")))))
        ((= name "done") (.. "(return (i32.const " (get (get C "layout") "done") "))"))
        (else (fail (.. "wat: " (get C "op") ": unknown end " name)))))

; ---- handlers ----

; The temporaries a handler's own body binds (not its cold handlers'): the highest index.
(define (wat-temps b)
  (cond ((not (= (kind b) "table")) -1)
        ((and (= (get b 1) "t") (= (len b) 2) (= (kind (get b 2)) "int")) (get b 2))
        ((= (get b 1) "rt") -1)
        (else (let ((top -1))
                (for (i 1 (len b)) (let ((n (wat-temps (get b i)))) (if (> n top) (set! top n))))
                top))))

(define (wat-locals body)
  (let ((out "(local $c i32) (local $w0 i64) (local $w1 i64) (local $to i64)"))
    (for (n 0 (wat-temps body))
      (let ((t (wat-temp n))) (set! out (.. out " (local $" t " i64) (local $" t "_1 i64) (local $" t "_c i32)"))))
    out))

(define (wat-handler C name body)
  (let ((r (wat-block C body #f (list))))
    (.. "(func $" name " (type $handler) (param $vm i64) (param $pc i64) (param $base i64) (result i32) "
        (wat-locals body) " " (get r 1)
        (if (get r 2) " unreachable" (wat-dispatch (wat-atom C "next") (wat-get "base"))) ")\n")))

; (rt B...): a cold handler of its own, tail-called.
(define (wat-cold C b)
  (let ((name (.. (get C "handler") "_slow" (get C "colds"))))
    (put! C "colds" (+ (get C "colds") 1))
    (let ((code (wat-handler C name (wat-cons "seq" (wat-tail b 2)))))
      (put! C "funcs" (.. (get C "funcs") code)))
    (wat-flow (.. "(return_call $" name " " (wat-get "vm") " " (wat-get "pc") " " (wat-get "base") ")") #t #t)))

; ---- the module ----

(define (wat-op P layout name body)
  (let ((C (table)))
    (put! C "prims" (get P "prims")) (put! C "layout" layout) (put! C "op" name)
    (for (i 1 (len SECTIONS)) (let ((k (get SECTIONS i))) (put! C k (get P k))))
    (put! C "handler" (.. "h_" name)) (put! C "colds" 0) (put! C "funcs" "")
    (wat-cell C body)
    (let ((hot (wat-handler C (get C "handler") body)))
      (.. hot (get C "funcs")))))

; The declarations a module collects while its handlers are printed, each with its seen-set.
(define SECTIONS '("imports" "imports-seen" "globals" "globals-seen"))

(define (wat-lines xs)
  (let ((out ""))
    (for (i 1 (len xs)) (set! out (.. out (get xs i) "\n")))
    out))

(define PREAMBLE
  "(type $handler (func (param i64 i64 i64) (result i32)))
(import \"core\" \"memory\" (memory i64 0))
(import \"core\" \"cells\" (table $cells 0 funcref))
(import \"act\" \"save\" (func $save (param i64 i64)))
")

; The module of every op and variant: imports (each prim used, each Rust constant), then handlers.
(define (wat-ops forms layout)
  (let ((P (wat-read forms)) (funcs ""))
    (for (i 1 (len SECTIONS)) (put! P (get SECTIONS i) (table)))
    (let ((ops (get P "ops")))
      (for (i 1 (len ops)) (set! funcs (.. funcs (wat-op P layout (get (get ops i) 1) (get (get ops i) 2))))))
    (.. "(module\n" PREAMBLE (wat-lines (get P "imports")) (wat-lines (get P "globals"))
        "(tag $lua_error)\n" funcs ")\n")))
)
