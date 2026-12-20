; rust-ops.qc: the interpreter's handlers printed as Rust, from the op forms of qc/ops/*.qc (the
; forms the reader reads). `(rust-ops forms paths)` returns the text of src/vm/ops_gen.rs,
; unformatted: `qx gen` (src/qc/rust_ops.rs) runs rustfmt on it. The module, in order: SOURCE, each
; op's handler and its cold handlers, `callees` (the callee table, the constants), `handler`,
; `specialized`, `operands` and PRIMS. The native QuenchCode and the primitives are printed by the
; Rust printers of qc-macro (defop/native.rs, defop/prim.rs).
;
; A Block form is a list: ("seq" B...), ("if" GUARD THEN [ELSE]), ("or" GUARD ELSE), ("rt" B...)
; and ("prim" NAME ARG...); a leaf is (r X [OFF]), (p X [OFF]), (k X), (i X), (n X [OFF]), (s d),
; (j d), (t N), or an atom: `next`, `cell`, an integer or a name. A name `OP:FACT` is a variant.
; A printed state is (list code ends saved st) for a Block, where `st` is the handler's
; `colds` (its cold handlers, in order) and `fresh` (the next local's number).

; ---- forms and tables ----

(define (ro-rec kvs) (ro-rec-from kvs 1 (table)))
(define (ro-rec-from kvs i t) (if (> i (len kvs)) t (ro-rec-from kvs (+ i 2) (assoc t (get kvs i) (get kvs (+ i 1))))))
(define (ro-from t i out) (if (> i (len t)) out (ro-from t (+ i 1) (conj out (get t i)))))
(define (ro-tail t i) (ro-from t i (list)))
(define (ro-take t n) (ro-take-from t 1 n (list)))
(define (ro-take-from t i n out) (if (> i n) out (ro-take-from t (+ i 1) n (conj out (get t i)))))
(define (ro-list x) (if (= (kind x) "table") x (fail (.. "rust-ops: a form is expected, got " (kind x)))))
(define (ro-sym? x) (= (kind x) "string"))
(define (ro-int? x) (= (kind x) "int"))
(define (ro-is? x s) (and (= (kind x) "table") (= (get x 1) s)))
(define (ro-head-is? x s) (= (get (ro-list x) 1) s))
(define (ro-nil? x) (= (kind x) "nil"))

; The items of list xs joined by sep.
(define (ro-join xs sep) (ro-join-from xs 1 sep ""))
(define (ro-cs xs) (ro-join xs ""))
(define (ro-join-from xs i sep acc)
  (if (> i (len xs)) acc (ro-join-from xs (+ i 1) sep (if (= i 1) (.. "" (get xs i)) (.. acc (.. sep (get xs i)))))))

; Sorted (by <) and without repeats.
(define (ro-sort xs) (ro-sort-from xs 1 (list)))
(define (ro-sort-from xs i out) (if (> i (len xs)) out (ro-sort-from xs (+ i 1) (ro-ins (get xs i) out 1 (list) ro-key))))
(define (ro-key x) x)
; x inserted into the sorted list xs, keyed by (key e) (the entries' key, or the entry itself).
(define (ro-ins x xs i acc key)
  (cond ((> i (len xs)) (conj acc x))
        ((< (key x) (key (get xs i))) (ro-from xs i (conj acc x)))
        (else (ro-ins x xs (+ i 1) (conj acc (get xs i)) key))))
(define (ro-uniq xs key) (ro-uniq-from xs 1 (list) key))
(define (ro-uniq-from xs i out key)
  (cond ((> i (len xs)) out)
        ((and (> i 1) (= (key (get xs i)) (key (get xs (- i 1))))) (ro-uniq-from xs (+ i 1) out key))
        (else (ro-uniq-from xs (+ i 1) (conj out (get xs i)) key))))
; The entries of xs sorted by their key (`(key e)`), with the first of each key kept.
(define (ro-sorted xs key) (ro-sort-by-from xs 1 (list) key))
(define (ro-sort-by-from xs i out key)
  (if (> i (len xs)) (ro-uniq out key) (ro-sort-by-from xs (+ i 1) (ro-ins (get xs i) out 1 (list) key) key)))

; The parts of text s between each byte ':' (or the separator sep).
(define (ro-split s sep) (text-split s sep))

; The Rust type a signature names (defop/prim.rs `rust_ty`).
(define RO-TYPES (ro-rec (list "value" "crate::value::Value" "word" "u64" "code" "*const u64"
  "slot" "*mut crate::value::Value" "pslot" "*const crate::value::Value" "func" "*mut crate::heap::func::Func"
  "str" "*mut crate::heap::str::Str" "site" "*mut crate::vm::site::Site" "cell" "*mut u64"
  "grow" "crate::heap::table::Grow" "usize" "usize" "i64" "i64" "bool" "bool" "unit" "()"
  "arith" "crate::vm::arith::Arith" "order" "crate::vm::arith::Order" "vm" "&mut crate::vm::Vm"
  "opt-next" "Option<crate::vm::frame::Next>")))
(define (ro-rust-ty s)
  (cond ((ro-nil? (get RO-TYPES s)) (if (ro-opt? s) (.. "Option<" (.. (ro-rust-ty (ro-strip s)) ">")) (fail (.. "prim signature: unknown type " s))))
        (else (get RO-TYPES s))))
(define (ro-opt? s) (let ((ps (ro-split s "-"))) (and (> (len ps) 1) (= (get ps 1) "opt"))))
(define (ro-strip s) (ro-join (ro-tail (ro-split s "-") 2) "-"))

; A payload's type: a coded result's value (defop/prim.rs `payload_ty`).
(define (ro-payload-ty s)
  (cond ((= s "value") "crate::value::Value")
        ((= s "bool") "bool")
        ((= s "unit") "()")
        ((= s "next") "crate::vm::frame::Next")
        ((ro-opt? s) (.. "Option<" (.. (ro-payload-ty (ro-strip s)) ">")))
        (else (ro-rust-ty s))))
; The payload of a coded prim's slot at a use of kind pk (`slot_payload`).
(define (ro-slot-payload pk ret) (ro-payload-ty (if (= pk "opt") (if (ro-opt? ret) (ro-strip ret) ret) ret)))

; ---- the model: the forms by name, the op Blocks instantiated, the arities ----

(define (ro-model forms)
  (let ((m (ro-collect forms 1 (ro-rec (list "prims" (table) "prim-names" (list) "costs" (list) "blocks" (table)
                                             "words" (table) "bodies" (list) "defops" (list))))))
    (ro-arities (ro-ops-of m))))

(define (ro-collect forms i m) (if (> i (len forms)) m (ro-collect forms (+ i 1) (ro-form (ro-list (get forms i)) m))))

(define (ro-form d m)
  (let ((h (get d 1)))
    (cond ((= h "defprim") (ro-defprim d m))
          ((= h "defblock") (assoc m "blocks" (assoc (get m "blocks") (get (ro-sig (get d 2)) 1) (list (ro-tail (ro-sig (get d 2)) 2) (get d 3)))))
          ((= h "defword") (ro-defword d m))
          ((= h "deflaw") (assoc m "bodies" (conj (get m "bodies") (get d 3))))
          ((= h "defop") (assoc m "defops" (conj (get m "defops") d)))
          (else (fail (.. "rust-ops: unknown form " h))))))
(define (ro-sig x) (ro-list x))

(define (ro-defword d m)
  (let ((sig (ro-sig (get d 2))))
    (assoc (assoc m "words" (assoc (get m "words") (get sig 1) (list (ro-tail sig 2) (get d 3))))
           "bodies" (conj (get m "bodies") (get d 3)))))

; (defprim NAME KIND PATH COST [(fn (PARAM...) EXPR)]): PATH a name, or (PATH PARAM-TYPE... RET-TYPE).
(define (ro-defprim d m)
  (let ((name (get d 2)) (pk (get d 3)) (px (get d 4)) (cost (get d 5)) (fx (get d 6)))
    (let ((sigd (= (kind px) "table")))
      (let ((path (if sigd (get px 1) px))
            (params (if sigd (ro-take (ro-tail px 2) (- (len px) 2)) (list)))
            (ret (if sigd (get px (len px)) nil)))
        (let ((body (if (ro-nil? fx) nil (ro-prim-body fx))))
          (assoc (assoc (assoc (assoc m "prims" (assoc (get m "prims") name
                                                   (ro-rec (list "kind" pk "path" path "sig" sigd "params" params "ret" ret "body" body))))
                               "prim-names" (conj (get m "prim-names") name))
                        "costs" (conj (get m "costs") (list name cost)))
                 "bodies" (if (ro-nil? fx) (get m "bodies") (conj (get m "bodies") fx))))))))

; (fn (PARAM...) EXPR): its parameters and its expression.
(define (ro-prim-body f)
  (let ((items (ro-list f)))
    (if (and (= (len items) 3) (= (get items 1) "fn")) (list (ro-list-or-empty (get items 2)) (get items 3)) (fail "rust-ops: a body is (fn (PARAM...) EXPR)"))))
(define (ro-list-or-empty x) (if (= (kind x) "table") x (list)))

; The op Blocks: each defop's rows (or its family) instantiated, in order.
(define (ro-ops-of m) (assoc m "ops" (ro-defops (get m "defops") 1 m (list))))
(define (ro-defops ds i m out)
  (if (> i (len ds)) out (ro-defops ds (+ i 1) m (ro-defop (get ds i) m out))))
(define (ro-defop d m out)
  (let ((sig (ro-sig (get d 2))))
    (let ((family (get sig 1)) (params (ro-tail sig 2)) (block (get d 3)))
      (if (< (len d) 4)
          (conj out (list family (ro-inline block m)))
          (ro-rows d 4 family params block m out)))))
(define (ro-rows d i family params block m out)
  (if (> i (len d)) out
      (let ((row (ro-list (get d i))))
        (if (not (= (len row) (+ (len params) 1))) (fail (.. "rust-ops: a row of " (.. family " does not bind its parameters")))
            (ro-rows d (+ i 1) family params block m
                     (conj out (list (get row 1) (ro-inline (ro-bind block params (ro-tail row 2)) m))))))))

; A Block with each (call NAME ARG...) replaced by the named block, its parameters bound.
(define (ro-inline b m)
  (if (= (kind b) "table")
      (let ((items (ro-map-inline b 1 m (list))))
        (if (= (get items 1) "call")
            (let ((d (get (get m "blocks") (get items 2))))
              (if (ro-nil? d) (fail (.. "rust-ops: no block " (get items 2)))
                  (ro-inline (ro-bind (get d 2) (get d 1) (ro-tail items 3)) m)))
            items))
      b))
(define (ro-map-inline b i m out) (if (> i (len b)) out (ro-map-inline b (+ i 1) m (conj out (ro-inline (get b i) m)))))

; b with each parameter name replaced by its argument.
(define (ro-bind b params args)
  (cond ((ro-sym? b) (let ((n (ro-position params b 1))) (if (= n 0) b (get args n))))
        ((= (kind b) "table") (ro-map-bind b 1 params args (list)))
        (else b)))
(define (ro-map-bind b i params args out) (if (> i (len b)) out (ro-map-bind b (+ i 1) params args (conj out (ro-bind (get b i) params args)))))
(define (ro-position xs s i) (cond ((> i (len xs)) 0) ((= (get xs i) s) i) (else (ro-position xs s (+ i 1)))))

; ---- arities: each prim's Rust argument count, from its uses (defop/model.rs `measure_arities`) ----

(define (ro-prim-of m name)
  (let ((p (get (get m "prims") name))) (if (ro-nil? p) (fail (.. "rust-ops: no prim " name)) p)))

(define (ro-arities m)
  (let ((seen (ro-uses-ops (get m "ops") 1 m (list))))
    (let ((seen2 (ro-body-uses-all (get m "bodies") 1 m seen)))
      (assoc m "arity" (ro-arity-from seen2 1 (table))))))
(define (ro-uses-ops ops i m seen)
  (if (> i (len ops)) seen (ro-uses-ops ops (+ i 1) m (ro-uses (get (get ops i) 2) m seen))))
(define (ro-body-uses-all bs i m seen)
  (if (> i (len bs)) seen (ro-body-uses-all bs (+ i 1) m (ro-body-uses (get bs i) m seen))))
(define (ro-arity-from seen i out)
  (if (> i (len seen)) out
      (let ((e (get seen i)))
        (let ((old (get out (get e 1))))
          (if (and (not (ro-nil? old)) (not (= old (get e 2))))
              (fail (.. "rust-ops: prim " (.. (get e 1) " used with two argument counts")))
              (ro-arity-from seen (+ i 1) (assoc out (get e 1) (get e 2))))))))

; The uses of a statement Block.
(define (ro-uses b m seen)
  (let ((items (ro-list b)))
    (let ((h (get items 1)))
      (cond ((or (= h "seq") (= h "rt")) (ro-uses-all items 2 m seen))
            ((or (= h "if") (= h "or")) (ro-uses-all items 3 m (ro-use-prim (ro-list (get items 2)) #t m seen)))
            ((= h "prim") (ro-use-prim items #t m seen))
            (else (fail (.. "rust-ops: unknown Block form " h)))))))
(define (ro-uses-all items i m seen) (if (> i (len items)) seen (ro-uses-all items (+ i 1) m (ro-uses (get items i) m seen))))

; The uses in a prim body or a defword: its prim forms, as expressions.
(define (ro-body-uses b m seen)
  (cond ((not (= (kind b) "table")) seen)
        ((ro-head-is? b "prim") (ro-use-prim b #f m seen))
        (else (ro-body-uses-items b 1 m seen))))
(define (ro-body-uses-items b i m seen) (if (> i (len b)) seen (ro-body-uses-items b (+ i 1) m (ro-body-uses (get b i) m seen))))

; (prim NAME ARG...): a use of NAME with its Rust arguments (the destination is none).
(define (ro-use-prim items stmt m seen)
  (let ((name (get items 2)) (args (ro-tail items 3)))
    (let ((pk (get (ro-prim-of m name) "kind")))
      (let ((dst (and stmt (or (= pk "val") (= pk "opt") (= pk "refine") (= pk "try") (= pk "frame")))))
        (let ((seen2 (if (= pk "end") seen (conj seen (list name (- (len args) (if dst 1 0)))))))
          (ro-use-args args 1 m seen2))))))
(define (ro-use-args args i m seen)
  (if (> i (len args)) seen
      (let ((a (get args i)))
        (ro-use-args args (+ i 1) m (if (ro-is? a "prim") (ro-use-prim a #f m seen) seen)))))

; ---- the constants a Block names: Rust paths, field offsets and type sizes (defop/model.rs `consts`) ----

; Entries (sort key, text) for the constants b names.
(define (ro-consts b acc)
  (cond ((ro-sym? b)
         (let ((ps (ro-split b ":")))
           (if (and (>= (len ps) 3) (= (get ps 2) "")) (conj acc (list (.. "0" b) (.. "(\"" (.. b (.. "\", (" (.. b ") as _)")))))) acc)))
        ((= (kind b) "table") (ro-consts-form b acc))
        (else acc)))
(define (ro-consts-form b acc)
  (let ((h (get b 1)))
    (cond ((and (= h "offset-of") (= (len b) 3) (ro-sym? (get b 2)) (ro-sym? (get b 3)))
           (conj acc (list (.. "1" (.. (get b 2) (.. " " (get b 3))))
                           (.. "(\"offset-of " (.. (get b 2) (.. " " (.. (get b 3) (.. "\", std::mem::offset_of!(" (.. (get b 2) (.. ", " (.. (get b 3) ") as u64)")))))))))))
          ((and (= h "size-of") (= (len b) 2) (ro-sym? (get b 2)))
           (conj acc (list (.. "2" (get b 2)) (.. "(\"size-of " (.. (get b 2) (.. "\", std::mem::size_of::<" (.. (get b 2) ">() as u64)")))))))
          (else (ro-consts-items b 1 acc)))))
(define (ro-consts-items b i acc) (if (> i (len b)) acc (ro-consts-items b (+ i 1) (ro-consts (get b i) acc))))

; ---- the handlers: one op's Block printed as its `h_<Op>` and its cold handlers ----

(define (ro-variant s) (if (= s "SelfOp") "SelfMethod" s))
(define (ro-hname name) (.. "h_" (ro-join (ro-split name ":") "_")))
(define (ro-fresh-state) (ro-rec (list "colds" (list) "fresh" 0)))
(define (ro-bump st) (assoc st "fresh" (+ (get st "fresh") 1)))
(define (ro-fresh-name st base) (.. base (.. "_" (.. (get st "fresh") ""))))

; One op: its handler, then its cold handlers in the order they were printed.
(define (ro-op name body m)
  (let ((ctx (ro-rec (list "m" m "op" (get (ro-split name ":") 1) "name" name))))
    (let ((r (ro-handler (ro-hname name) (list body) #f ctx (ro-fresh-state))))
      (.. (get r 1) (ro-join (get (get r 2) "colds") "")))))

; A handler (or a cold one) over the Blocks bs: (list text st).
(define (ro-handler hname bs cold ctx0 st)
  (let ((ctx (assoc ctx0 "reads" (ro-reads-list bs (get ctx0 "m") 1 (list)))))
  (let ((r (ro-seq bs 1 #f ctx st "")))
    (let ((code (if (get r 2) (get r 1) (.. (get r 1) "dispatch!(vm, unsafe { pc.add(NEXT) }, base);"))))
      (let ((decls (ro-decls (ro-read-temps (ro-temps-of-all bs 1 (list)) (get ctx "reads") 1 (list))))
            (attrs (if cold "#[allow(non_snake_case, unused_variables, unused_unsafe, dead_code, clippy::all)]#[cold]#[inline(never)]" "#[allow(non_snake_case, unused_variables, unused_unsafe, dead_code, clippy::all)]")))
        (let ((head (.. "pub(crate) extern \"rust-preserve-none\" fn " (.. hname "(vm: &mut Vm, pc: *const u64, base: *mut Value) -> Status { const OP: Op = Op::"))))
          (let ((body (.. (ro-variant (get ctx "op")) (.. "; const NEXT: usize = words(OP); let i = I(pc); " (.. decls (.. code " }"))))))
            (list (.. attrs (.. head body)) (get r 4)))))))))

(define (ro-decls ns) (ro-decls-from ns 1 ""))
(define (ro-decls-from ns i acc) (if (> i (len ns)) acc (ro-decls-from ns (+ i 1) (.. acc (.. "let t_" (.. (get ns i) "; "))))))
(define (ro-temps-of-all bs i acc) (if (> i (len bs)) (ro-sort-ints acc) (ro-temps-of-all bs (+ i 1) (ro-temps (get bs i) acc))))
(define (ro-sort-ints xs) (ro-uniq (ro-sorted xs ro-key) ro-key))

; The temporaries (t N) a Block binds, not those of its rt handlers.
(define (ro-temps b acc)
  (cond ((not (= (kind b) "table")) acc)
        ((and (= (get b 1) "t") (= (len b) 2) (ro-int? (get b 2))) (conj acc (get b 2)))
        ((= (get b 1) "rt") acc)
        (else (ro-temps-items b 1 acc))))
(define (ro-temps-items b i acc) (if (> i (len b)) acc (ro-temps-items b (+ i 1) (ro-temps (get b i) acc))))

; A sequence of Blocks: (list code ends saved st). Falling past a handler's end is an error.
(define (ro-seq bs i saved ctx st acc)
  (if (> i (len bs)) (list acc #f saved st)
      (let ((r (ro-blk (get bs i) saved ctx st)))
        (if (get r 2)
            (if (< i (len bs)) (fail "rust-ops: a Block after the handler ended")
                (list (.. acc (get r 1)) #t (get r 3) (get r 4)))
            (ro-seq bs (+ i 1) (get r 3) ctx (get r 4) (.. acc (get r 1)))))))

(define (ro-blk b saved ctx st)
  (let ((items (ro-list b)))
    (let ((h (get items 1)))
      (cond ((= h "seq") (ro-seq (ro-tail items 2) 1 saved ctx st ""))
            ((= h "if") (ro-guarded (get items 2) (get items 3) (get items 4) saved ctx st))
            ((= h "or") (ro-guarded (get items 2) nil (get items 3) saved ctx st))
            ((= h "rt") (ro-cold (ro-tail items 2) saved ctx st))
            ((= h "prim") (ro-prim (ro-tail items 2) saved ctx st))
            (else (fail (.. "rust-ops: unknown Block form " h)))))))

; A branch: its Block, or nothing when it has none.
(define (ro-arm b saved ctx st) (if (ro-nil? b) (list "" #f saved st) (ro-blk b saved ctx st)))

; (if GUARD THEN ELSE) and (or GUARD ELSE): an opt guard binds its destination, a test only branches.
(define (ro-guarded guard th el saved ctx st)
  (let ((g (ro-list guard)))
    (if (not (= (get g 1) "prim")) (fail "rust-ops: a guard is a prim")
        (ro-guarded-call guard th el saved ctx st (get g 2) (ro-callee (get g 2) ctx)))))
(define (ro-guarded-call guard th el saved ctx st name cl)
  (let ((g (ro-list guard)) (pk (get cl 2)) (path (get cl 3)))
    (let ((optish (or (= pk "opt") (= pk "refine"))))
      (let ((dst (if optish (get g 3) nil))
            (c (if (= pk "opt") (ro-coded path (if optish (ro-tail g 4) (ro-tail g 3)) ctx st) (ro-call path (if optish (ro-tail g 4) (ro-tail g 3)) ctx st))))
        (let ((tr (ro-arm th saved ctx (get c 4))))
          (let ((er (ro-arm el saved ctx (get tr 4))))
            (ro-guard-result pk dst (ro-prim-of (get ctx "m") name) c tr er ctx)))))))
(define (ro-guard-result pk dst prim c tr er ctx)
  (let ((tf (get tr 2)) (ef (get er 2)))
    (let ((ends (and tf ef)) (outsaved (if tf (if ef (and (get tr 3) (get er 3)) (get tr 3)) (get er 3))))
      (let ((code (ro-guard-code pk dst prim (get c 2) (get c 3) (get tr 1) (get er 1) ctx)))
        (list (.. (get c 1) code) ends outsaved (get er 4))))))

; The code of a guard: the match over its call, or the if.
(define (ro-guard-code pk dst prim call o then else ctx)
  (cond ((and (= pk "opt") (not (ro-nil? dst)))
         (ro-cs (list "match " call " { crate::vm::wire::NONE => { " else " } c => { " (ro-store dst (ro-decode o (ro-slot-payload "opt" (get prim "ret"))) ctx) then " } }")))
        ((and (= pk "refine") (not (ro-nil? dst)))
         (ro-cs (list "match " call " { Some(v) => { " (ro-store dst "v" ctx) then " } None => { " else " } }")))
        ((= pk "test") (ro-cs (list "if " call " { " then " } else { " else " }")))
        (else (fail "rust-ops: not a guard"))))

; The decode of a coded call's payload o as ty.
(define (ro-decode o ty) (.. "<" (.. ty (.. " as crate::vm::wire::Decode>::decode(c, &" (.. o ")")))))

; A statement: the store of v to a temporary or a register.
(define (ro-store dst v ctx)
  (let ((h (get dst 1)))
    (cond ((= h "t") (if (ro-in? (get ctx "reads") (get dst 2)) (.. "t_" (.. (get dst 2) (.. " = " (.. v ";")))) (.. v ";")))
          ((= h "r") (.. "set(base, " (.. (ro-field dst #f) (.. ", " (.. v ");")))))
          (else (fail (.. "rust-ops: not a destination " h))))))

(define (ro-cold bs saved ctx st)
  (let ((name (.. (ro-hname (get ctx "name")) (.. "_slow" (.. (len (get st "colds")) "")))))
    (let ((r (ro-handler name bs #t ctx st)))
      (list (.. "become " (.. name "(vm, pc, base);")) #t #t (assoc (get r 2) "colds" (conj (get (get r 2) "colds") (get r 1)))))))

; The callee of a prim: its kind and its Rust path (the name, for an end).
(define (ro-callee name ctx)
  (let ((p (ro-prim-of (get ctx "m") name)))
    (list name (get p "kind") (if (= (get p "kind") "end") name (get p "path")))))

; A prim use: (prim NAME ARG...) with NAME's kind and call.
(define (ro-prim items saved ctx st)
  (let ((cl (ro-callee (get items 1) ctx)))
    (let ((pk (get cl 2)) (path (get cl 3)) (args (ro-tail items 2)))
      (let ((p (ro-prim-of (get ctx "m") (get items 1))))
        (ro-prim-use pk path args p saved ctx st)))))
(define (ro-prim-use pk path args p saved ctx st)
  (cond ((= pk "val")
         (let ((c (ro-call path (ro-tail args 2) ctx st)))
           (list (.. (get c 1) (ro-store (get args 1) (get c 2) ctx)) #f saved (get c 4))))
        ((= pk "act")
         (let ((c (ro-call path args ctx st)))
           (list (.. (get c 1) (.. (get c 2) ";")) #f saved (get c 4))))
        ((= pk "sync")
         (let ((c (ro-call path args ctx st)))
           (list (.. (ro-save saved) (.. (get c 1) (.. (get c 2) ";"))) #f #t (get c 4))))
        ((= pk "try")
         (let ((c (ro-coded path (ro-tail args 2) ctx st)))
           (let ((got (ro-tried (get c 2) (get c 3) (ro-slot-payload "try" (get p "ret")))))
             (list (.. (ro-save saved) (.. (get c 1) (ro-store (get args 1) got ctx))) #f #t (get c 4)))))
        ((= pk "frame")
         (let ((c (ro-coded path (ro-tail args 2) ctx st)))
           (let ((got (ro-tried (get c 2) (get c 3) (ro-slot-payload "frame" (get p "ret")))))
             (list (.. (get c 1) (ro-store (get args 1) got ctx)) #f #t (get c 4)))))
        ((= pk "try-act")
         (let ((c (ro-coded path args ctx st)))
           (list (.. (ro-save saved) (.. (get c 1) (.. (ro-failed (get c 2)) ";"))) #f #t (get c 4))))
        ((= pk "end")
         (let ((e (ro-end path args ctx st)))
           (list (get e 1) #t saved (get e 2))))
        (else (fail (.. "rust-ops: a guard outside if: " path)))))

(define (ro-save saved) (if saved "" "vm.save(unsafe { pc.add(NEXT) });"))
(define (ro-tried call o ty) (.. "match " (.. call (.. " { crate::vm::wire::ERR => return Status::Error, c => " (.. (ro-decode o ty) " }")))))
(define (ro-failed call) (.. "match " (.. call " { crate::vm::wire::ERR => return Status::Error, _ => {} }")))

; goto PC, enter (PC, BASE), done or leave: the chain's end, as (list code st).
(define (ro-end name args ctx st)
  (cond ((= name "goto")
         (let ((o (ro-operand (get args 1) ctx st)))
           (list (.. (get o 1) (.. "dispatch!(vm, " (.. (get o 2) ", base);"))) (get o 3))))
        ((= name "enter")
         (let ((o (ro-operand (get args 1) ctx st)))
           (list (.. (get o 1) (.. "dispatch!(vm, " (.. (get o 2) (.. ".0, " (.. (get o 2) ".1);"))))) (get o 3))))
        ((or (= name "done") (= name "leave")) (list "return Status::Done;" st))
        (else (fail (.. "rust-ops: unknown end " name)))))

; A call of f over args: (list pre call "" st).
(define (ro-call f args ctx st)
  (let ((o (ro-operands args 1 ctx st "" (list))))
    (list (get o 1) (.. f (.. "(" (.. (ro-join (get o 2) ", ") ")"))) "" (get o 3))))

; A call of a coded prim: its slot is a fresh local the payload is read from: (list pre call slot st).
(define (ro-coded f args ctx st)
  (let ((o (ro-operands args 1 ctx st "" (list))))
    (let ((slot (ro-fresh-name (get o 3) "o")) (st2 (ro-bump (get o 3))))
      (list (.. (get o 1) (.. "let mut " (.. slot " = crate::vm::wire::Out::default();")))
            (.. f (.. "(" (.. (ro-join (conj (get o 2) (.. "&mut " slot)) ", ") ")")))
            slot st2))))

; The operands of a call, in order: (list pre exprs st).
(define (ro-operands args i ctx st pre exprs)
  (if (> i (len args)) (list pre exprs st)
      (let ((o (ro-operand (get args i) ctx st)))
        (ro-operands args (+ i 1) ctx (get o 3) (.. pre (get o 1)) (conj exprs (get o 2))))))

; An operand: a leaf, or a nested value prim bound to a fresh local first. (list setup expr st).
(define (ro-operand a ctx st)
  (cond ((not (= (kind a) "table")) (list "" (ro-atom a) st))
        ((not (= (get a 1) "prim")) (list "" (ro-leaf a) st))
        (else
         (let ((cl (ro-callee (get a 2) ctx)))
           (if (not (or (= (get cl 2) "val") (= (get cl 2) "test"))) (fail "rust-ops: a nested prim is a value or a test")
               (let ((c (ro-call (get cl 3) (ro-tail a 3) ctx st)))
                 (let ((name (ro-fresh-name (get c 4) "e")))
                   (list (.. (get c 1) (.. "let " (.. name (.. " = " (.. (get c 2) ";"))))) name (ro-bump (get c 4))))))))))

(define (ro-atom a)
  (cond ((ro-int? a) (.. a ""))
        ((= a "next") "unsafe { pc.add(NEXT) }")
        ((= a "cell") "pc.cast_mut()")
        (else a)))

; A leaf of a Block: a register, an address, a constant, an immediate, a field, a site, a target or a temporary.
(define (ro-leaf items)
  (let ((h (get items 1)))
    (cond ((= h "r") (.. "reg(base, " (.. (ro-field items #f) ")")))
          ((= h "p") (.. "at(base, " (.. (ro-field items #f) ")")))
          ((= h "k") "i.konst(OP)")
          ((= h "i") (.. "Value::int(" (.. (ro-field items #t) ")")))
          ((= h "n") (ro-field items #f))
          ((= h "s") "i.site()")
          ((= h "j") "i.target()")
          ((= h "t") (.. "t_" (.. (get items 2) "")))
          (else (fail (.. "rust-ops: unknown leaf " h))))))
(define (ro-field items signed)
  (let ((f (get items 2)))
    (.. "i." (.. (if signed (.. "s" f) f) (.. "()" (if (ro-int? (get items 3)) (.. "+" (.. (get items 3) "")) ""))))))

; ---- the module's other parts: SOURCE, callees, handler, specialized, operands, PRIMS ----

(define RO-UPPER (ro-rec (list "a" "A" "b" "B" "c" "C" "d" "D" "e" "E" "f" "F" "g" "G" "h" "H" "i" "I" "j" "J" "k" "K" "l" "L" "m" "M"
  "n" "N" "o" "O" "p" "P" "q" "Q" "r" "R" "s" "S" "t" "T" "u" "U" "v" "V" "w" "W" "x" "X" "y" "Y" "z" "Z")))
(define (ro-upper f) (let ((u (get RO-UPPER f))) (if (ro-nil? u) (fail (.. "rust-ops: no Field for " f)) u)))

(define (ro-source-text paths)
  (.. "#[cfg(feature = \"clif\")] pub(crate) const SOURCE: &str = concat!(" (.. (ro-join (ro-map-path paths 1 (list)) ", ") ");")))
(define (ro-map-path paths i out)
  (if (> i (len paths)) out
      (ro-map-path paths (+ i 1) (conj out (.. "include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/" (.. (get paths i) "\"))"))))))

(define (ro-ekey e) (get e 1))
(define (ro-callable m)
  (let ((names (ro-sort (get m "prim-names"))))
    (ro-callable-from names 1 m (list))))
(define (ro-callable-from names i m out)
  (if (> i (len names)) out
      (let ((n (get names i)))
        (let ((p (ro-prim-of m n)) (ar (get (get m "arity") n)))
          (ro-callable-from names (+ i 1) m
            (if (and (ro-nil? (get p "body")) (not (= (get p "kind") "end")) (not (= (get p "kind") "refine")) (not (ro-nil? ar)))
                (conj out n) out))))))

; The concatenation of two lists, and the Rust types of a list of signature types.
(define (ro-cat a b) (ro-from b 1 (ro-from a 1 (list))))
(define (ro-rust-tys ss i out) (if (> i (len ss)) out (ro-rust-tys ss (+ i 1) (conj out (ro-rust-ty (get ss i))))))

; One callable prim's row of the callee table: (list row types), types the signature names.
(define (ro-row n m)
  (let ((p (ro-prim-of m n)))
    (let ((pk (get p "kind")) (ps (get p "params")) (ret (get p "ret")) (ar (get (get m "arity") n)))
      (let ((coded (or (= pk "try") (= pk "try-act") (= pk "opt") (= pk "frame")))
            (effect (or (= pk "act") (= pk "sync"))))
        (let ((inputs (ro-cat (if coded (list (ro-rust-ty "vm")) (list)) (ro-rust-tys ps 1 (list)))))
          (if (not (= (len inputs) ar)) (fail (.. "rust-ops: argument count of " n))
              (ro-row-text n p ar pk ret coded effect inputs ps)))))))
(define (ro-row-text n p ar pk ret coded effect inputs ps)
  (let ((params (if coded (conj inputs (ro-cs (list "*mut crate::vm::wire::Out<" (ro-slot-payload pk ret) ">"))) inputs)))
    (let ((result (ro-result coded effect ret)))
      (let ((text (ro-cs (list "Callee { name: \"" n "\", addr: (" (get p "path") " as extern \"rust-preserve-none\" fn(" (ro-join params ", ") ") -> " (get result 2)
                               ") as usize, nargs: " ar "usize, result: crate::vm::wire::Return::" (get result 1) " }"))))
        (list text (if (or coded effect) ps (ro-cat ps (list ret))))))))
(define (ro-result coded effect ret)
  (cond (coded (list "Coded" "u64"))
        (effect (if (= ret "unit") (list "Effect" (ro-rust-ty ret)) (fail "rust-ops: an effect must return unit")))
        (else (list "Word" (ro-rust-ty ret)))))

; `pub mod callees`: the words check, the callee table and the constants.
(define (ro-callees m)
  (let ((rows (ro-callable-rows (ro-callable m) 1 m (list) (list))))
    (let ((types (ro-uniq (ro-sort (ro-cat (list "vm") (get rows 2))) ro-key)))
      (ro-cs (list "#[cfg(feature = \"clif\")] pub mod callees { use super::*; use crate::vm::wire::Callee; "
                   "const fn word<T: crate::vm::wire::Word>() {} const _: () = { "
                   (ro-words-text (ro-rust-tys types 1 (list)) 1 "") "}; "
                   "pub fn table() -> Vec<Callee> { vec![" (ro-join (get rows 1) ", ") "] } "
                   "pub fn consts() -> Vec<(&'static str, u64)> { vec![" (ro-join (ro-entry-texts (ro-sorted (ro-consts-all m) ro-ekey) 1 (list)) ", ") "] } }")))))
(define (ro-words-text ts i acc) (if (> i (len ts)) acc (ro-words-text ts (+ i 1) (.. acc (.. "word::<" (.. (get ts i) ">(); "))))))
(define (ro-entry-texts es i out) (if (> i (len es)) out (ro-entry-texts es (+ i 1) (conj out (get (get es i) 2)))))

; (list rows types) over the callable names.
(define (ro-callable-rows names i m rows types)
  (if (> i (len names)) (list rows types)
      (let ((r (ro-row (get names i) m)))
        (ro-callable-rows names (+ i 1) m (conj rows (get r 1)) (ro-cat types (get r 2))))))

; The constants the ops and their bodies name, as entries (sort key, text).
(define (ro-consts-all m)
  (let ((acc (ro-consts-of (get m "ops") 1 (list))))
    (ro-consts-of-bodies (get m "bodies") 1 acc)))
(define (ro-consts-of ops i acc) (if (> i (len ops)) acc (ro-consts-of ops (+ i 1) (ro-consts (get (get ops i) 2) acc))))
(define (ro-consts-of-bodies bs i acc) (if (> i (len bs)) acc (ro-consts-of-bodies bs (+ i 1) (ro-consts (get bs i) acc))))

; The Rust rows of `handler`, `specialized`, `operands` and PRIMS.
(define (ro-variant-of name) (get (ro-split name ":") 1))
(define (ro-fact-of name) (get (ro-split name ":") 2))
(define (ro-handler-fn ops)
  (.. "pub const fn handler(op: Op) -> Handler { match op { " (.. (ro-arms-of ops 1 #f "") "} }")))
(define (ro-arms-of ops i variants acc)
  (if (> i (len ops)) acc
      (let ((name (get (get ops i) 1)))
        (let ((variant (ro-variant-of name)) (is-variant (not (= (len (ro-split name ":")) 1))))
          (ro-arms-of ops (+ i 1) variants
            (if (= is-variant variants)
                (.. acc (if variants
                          (.. "(Op::" (.. (ro-variant (ro-variant-of name)) (.. ", Fact::" (.. (ro-fact-of name) (.. ") => Some(" (.. (ro-hname name) "), "))))))
                          (.. "Op::" (.. (ro-variant name) (.. " => " (.. (ro-hname name) ", "))))))
                acc))))))
(define (ro-specialized-fn ops)
  (.. "pub const fn specialized(op: Op, fact: Fact) -> Option<Handler> { match (op, fact) { " (.. (ro-arms-of ops 1 #t "") "_ => None, } }")))

(define (ro-operands-fn m ops)
  (.. "pub const fn operands(op: Op) -> Operands { match op { " (.. (ro-operand-arms ops 1 "") "} }")))
(define (ro-operand-arms ops i acc)
  (if (> i (len ops)) acc
      (let ((name (get (get ops i) 1)))
        (if (= (len (ro-split name ":")) 1)
            (ro-operand-arms ops (+ i 1) (ro-cs (list acc "Op::" (ro-variant name) " => Operands { konst: " (ro-konst-field (ro-leaves (get (get ops i) 2) (list)))
                                                      ", jumps: " (ro-has (ro-leaves (get (get ops i) 2) (list)) "j") ", cached: " (ro-has (ro-leaves (get (get ops i) 2) (list)) "s") " }, ")))
            (ro-operand-arms ops (+ i 1) acc)))))
(define (ro-has ls k) (if (ro-leaf-kind? ls k 1) "true" "false"))
(define (ro-leaf-kind? ls k i) (cond ((> i (len ls)) #f) ((= (get (get ls i) 1) k) #t) (else (ro-leaf-kind? ls k (+ i 1)))))
; The constant field of the leaves ls: Some(Field::X) when one field is named, None when none is.
(define (ro-konst-field ls)
  (let ((ks (ro-uniq (ro-sort (ro-konst-names ls 1 (list))) ro-key)))
    (cond ((= (len ks) 0) "None")
          ((= (len ks) 1) (.. "Some(Field::" (.. (ro-upper (get ks 1)) ")")))
          (else (fail "rust-ops: an op names two constant fields")))))
(define (ro-konst-names ls i out)
  (if (> i (len ls)) out
      (ro-konst-names ls (+ i 1) (if (= (get (get ls i) 1) "k") (conj out (get (get ls i) 2)) out))))

; The leaves (list kind field) of a Block, in order.
(define (ro-leaves b acc)
  (cond ((not (= (kind b) "table")) acc)
        ((and (= (get b 1) "let") (= (len b) 3))
         (ro-leaves (get b 3) (ro-leaves-items (ro-tail (get b 2) 2) 1 acc)))
        ((and (ro-sym? (get b 1)) (= (len (get b 1)) 1) (> (len b) 1) (ro-sym? (get b 2)))
         (conj acc (list (get b 1) (get b 2))))
        (else (ro-leaves-items b 1 acc))))
(define (ro-leaves-items b i acc) (if (> i (len b)) acc (ro-leaves-items b (+ i 1) (ro-leaves (get b i) acc))))

(define (ro-prims-text m)
  (.. "pub const PRIMS: &[(&str, u32)] = &[" (.. (ro-join (ro-cost-texts (get m "costs") 1 (list)) ", ") "];")))
(define (ro-cost-texts cs i out)
  (if (> i (len cs)) out
      (ro-cost-texts cs (+ i 1) (conj out (.. "(\"" (.. (get (get cs i) 1) (.. "\", " (.. (get (get cs i) 2) ")"))))))))

; The file: SOURCE, the handlers, the callees, handler, specialized, operands and PRIMS.
(define (rust-ops forms paths)
  (let ((m (ro-model forms)))
    (let ((ops (get m "ops")))
      (.. (ro-source-text paths)
        (.. (ro-ops-text ops 1 m "")
          (.. (ro-callees m)
            (.. (ro-handler-fn ops)
              (.. (ro-specialized-fn ops)
                (.. (ro-operands-fn m ops) (ro-prims-text m))))))))))
(define (ro-ops-text ops i m acc)
  (if (> i (len ops)) acc
      (ro-ops-text ops (+ i 1) m (.. acc (ro-op (get (get ops i) 1) (get (get ops i) 2) m)))))

; ---- the temporaries a handler reads: a store to one nobody reads is the value alone ----

(define (ro-in? xs x) (> (ro-position xs x 1) 0))
(define (ro-reads-list bs m i acc) (if (> i (len bs)) acc (ro-reads-list bs m (+ i 1) (ro-reads-stmt (get bs i) m acc))))
; The temporaries read by a statement Block (its rt handlers are functions of their own).
(define (ro-reads-stmt b m acc)
  (if (not (= (kind b) "table")) acc
      (let ((h (get b 1)))
        (cond ((= h "seq") (ro-reads-list b m 2 acc))
              ((= h "if") (ro-reads-stmt (get b 4) m (ro-reads-stmt (get b 3) m (ro-reads-prim (get b 2) m acc))))
              ((= h "or") (ro-reads-stmt (get b 3) m (ro-reads-prim (get b 2) m acc)))
              ((= h "prim") (ro-reads-prim b m acc))
              (else acc)))))
; A statement prim (or guard): its destination is not read; its other operands are.
(define (ro-reads-prim b m acc)
  (let ((pk (get (ro-prim-of m (get b 2)) "kind")))
    (ro-reads-exprs b (if (or (= pk "val") (= pk "opt") (= pk "refine") (= pk "try") (= pk "frame")) 4 3) acc)))
(define (ro-reads-exprs b i acc) (if (> i (len b)) acc (ro-reads-exprs b (+ i 1) (ro-reads-expr (get b i) acc))))
(define (ro-reads-expr x acc)
  (cond ((not (= (kind x) "table")) acc)
        ((and (= (get x 1) "t") (= (len x) 2) (ro-int? (get x 2))) (conj acc (get x 2)))
        ((= (get x 1) "prim") (ro-reads-exprs x 3 acc))
        (else acc)))
; The temporaries of xs that are read (the declared ones).
(define (ro-read-temps xs reads i out)
  (if (> i (len xs)) out (ro-read-temps xs reads (+ i 1) (if (ro-in? reads (get xs i)) (conj out (get xs i)) out))))
