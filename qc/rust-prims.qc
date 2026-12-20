; rust-prims.qc: the primitives' machine bodies printed as Rust functions, from the prim rows of
; qc/ops/prims.qc. `(rust-prims forms)` returns the text of src/vm/prims_gen.rs, unformatted: `qx gen`
; (src/qc/rust_ops.rs) runs rustfmt on it. Each row with a body `(fn (PARAM...) EXPR)` becomes the
; `pub(crate) fn` its path names, with the signature the row declares (`(PATH PARAM-TYPE... RET-TYPE)`).
; The body is lowered one machine form to one Rust expression over u64 words: a defword (or a body
; prim) is unfolded at its use, its parameters let-bound once (a symbol argument is an alias), a case
; on a static parameter is a Rust match, and an opt body's some/none are the Option the signature
; names. Types cross the words at the boundary only (rust-ops.qc's RO-TYPES vocabulary).
;
; A lowered expression is (list TEXT TYPE N): its Rust text, its type (word, bool, float, opt, opt2,
; unit, static) and the fresh-name counter N after it. An environment maps a name to (list LOCAL TYPE).
; Names are numbered in the order the body is lowered, as the Rust printer this replaces did (deleted)
; numbered them.

; ---- names, paths and types ----

(define (rp-p x) (if (rp-wrapped? x) x (.. "(" (.. x ")"))))
(define (rp-cast-ptr x ty) (ro-cs (list (rp-p x) " as usize as " ty)))
(define (rp-fresh base n) (list (.. base (.. "_" (.. (+ n 1) ""))) (+ n 1)))
(define (rp-static? s) (or (= s "arith") (= s "order") (= s "grow")))

; The parts of a path between its `::` separators, empty parts dropped.
(define (rp-segs xs i out) (if (> i (len xs)) out (rp-segs xs (+ i 1) (if (= (get xs i) "") out (conj out (get xs i))))))
(define (rp-split s) (rp-segs (ro-split s ":") 1 (list)))

; A signature's path as Rust: prim:: names the primitives' module, Arith:: and Order:: the arith module.
(define (rp-path s)
  (let ((parts (ro-split s ":")))
    (cond ((and (= (get parts 1) "prim") (= (get parts 2) "")) (.. "crate::vm::prim::" (ro-join (ro-tail parts 3) ":")))
          ((and (or (= (get parts 1) "Arith") (= (get parts 1) "Order")) (= (get parts 2) "")) (.. "crate::vm::arith::" s))
          ((and (= (get parts 1) "Vm") (= (get parts 2) "")) (.. "crate::vm::Vm::" (ro-join (ro-tail parts 3) ":")))
          (else s))))

; The Rust type of a signature type, and of a result's payload (rp-body-ty decides the lowering).
(define (rp-body-ty s)
  (cond ((= s "bool") "bool")
        ((= s "unit") "unit")
        ((= s "opt-next") "opt2")
        ((ro-opt? s) "opt")
        ((or (= s "value") (= s "word") (= s "usize") (= s "i64") (= s "code") (= s "slot") (= s "pslot") (= s "func") (= s "str") (= s "site")) "word")
        (else (fail (.. "prim signature: " (.. s " is not a result"))))))

; A word as the Rust value of type s (a result, or an argument of a Rust function).
(define (rp-from-word s w)
  (cond ((= s "value") (.. "crate::value::Value" (rp-p (rp-unparen w))))
        ((= s "word") w)
        ((= s "usize") (ro-cs (list (rp-p w) " as usize")))
        ((= s "i64") (ro-cs (list (rp-p w) " as i64")))
        ((= s "bool") (ro-cs (list (rp-p w) " != 0")))
        ((or (= s "code") (= s "slot") (= s "pslot") (= s "func") (= s "str") (= s "site")) (rp-cast-ptr w (ro-rust-ty s)))
        ((= s "vm") (ro-cs (list "unsafe { &mut *" (rp-p (ro-cs (list (rp-p w) " as usize as *mut crate::vm::Vm"))) " }")))
        (else (fail (.. "prim signature: no word for " s)))))

; The word of a Rust value x of type s (a parameter, or a Rust function's result).
(define (rp-to-word s x)
  (cond ((= s "value") (ro-cs (list x ".0")))
        ((= s "word") x)
        ((or (= s "usize") (= s "i64") (= s "bool")) (ro-cs (list (rp-p x) " as u64")))
        ((or (= s "code") (= s "slot") (= s "pslot") (= s "func") (= s "str") (= s "site")) (rp-cast-ptr x "u64"))
        ((= s "vm") (ro-cs (list (rp-p x) " as *mut crate::vm::Vm as usize as u64")))
        (else (fail (.. "prim signature: no word from " s)))))

; Converts the text c of type from to type to.
(define (rp-coerce c from to)
  (cond ((= from to) c)
        ((and (= from "bool") (= to "word")) (ro-cs (list (rp-p c) " as u64")))
        ((and (= from "word") (= to "bool")) (ro-cs (list "(" (rp-p c) " != 0)")))
        ((= to "unit") (ro-cs (list "{ let _ = " c "; }")))
        (else (fail (.. "prim body: a " (.. from (.. " where a " (.. to " is wanted"))))))))

;; ---- redundant outer parentheses: Rust's unused_parens lint fires on them at a condition, a let value,
; a block's tail and an argument, so those positions take the text without its outer pair. A text
; is wrapped when its first `(` closes at its last `)`: the depths of its `)`-separated pieces stay
; above zero until the last one (text-split is the only text operation the printer has).
(define (rp-opens p) (- (len (text-split p "(")) 1))
(define (rp-closes ps i d)
  (let ((d2 (+ d (rp-opens (get ps i)))))
    (if (= i (- (len ps) 1)) (= d2 1) (and (> d2 1) (rp-closes ps (+ i 1) (- d2 1))))))
(define (rp-wrapped? s)
  (let ((ps (text-split s ")")))
    (and (> (len (text-split s "(")) 1) (= (get (text-split s "(") 1) "") (> (len ps) 1) (= (get ps (len ps)) "") (rp-closes ps 1 0))))
; The text without its outer pair.
(define (rp-unparen s)
  (if (rp-wrapped? s)
      (let ((s1 (ro-join (ro-tail (text-split s "(") 2) "(")))
        (ro-join (ro-take (text-split s1 ")") (- (len (text-split s1 ")")) 1)) ")"))
      s))

; ---- the body's forms ----

; e lowered in type want (nil: in its own type).
(define (rp-lower m env e want n)
  (let ((r (rp-form m env e want n)))
    (if (ro-nil? want) r (list (rp-coerce (get r 1) (get r 2) want) want (get r 3)))))

(define (rp-form m env e want n)
  (cond ((= (kind e) "string") (rp-name env e n))
        ((= (kind e) "int") (list (ro-cs (list "(" (.. e "") "i64) as u64")) "word" n))
        (else (rp-list m env e want n))))

; A name: a constant (its path, as a word), or a parameter in scope.
; The constants already of type u64 (the rest are cast).
(define RP-U64-CONSTS (ro-rec (list "TAG_INT" "" "TAG_TABLE" "" "TAG_STR" "" "TAG_FUNC" "" "TAG_BIGINT" ""
  "TAG_BLOCK" "" "TAG_MIN" "" "NIL_BITS" "" "FALSE_BITS" "" "TRUE_BITS" "" "PAYLOAD_MASK" "" "SIGN_BIT" "" "NAN_WORD" ""
  "KIND_ANY" "" "KIND_FLOAT" "")))
(define (rp-name env name n)
  (cond ((> (len (ro-split name ":")) 1)
         (let ((c (get (ro-split name ":") (len (ro-split name ":")))))
           (list (if (ro-nil? (get RP-U64-CONSTS c)) (ro-cs (list (rp-p (rp-path name)) " as u64")) (rp-path name)) "word" n)))
        ((ro-nil? (get env name)) (fail (.. "prim body: " (.. name " is not bound"))))
        (else (list (get (get env name) 1) (get (get env name) 2) n))))

(define (rp-want m env e ty n) (rp-lower m env e ty n))

(define (rp-arity args k head)
  (if (= (len args) k) #t (fail (.. "prim body: " (.. head (.. " takes " (.. (.. k "") (.. " arguments, got " (.. (len args) "")))))))))

(define (rp-list m env e want n)
  (let ((items (ro-list e)))
    (let ((h (get items 1)))
      (if (= (kind h) "string") (rp-dispatch m env h (ro-tail items 2) want n) (fail "prim body: a form names no head")))))

(define (rp-dispatch m env h args want n)
  (cond ((= h "seq") (rp-seq m env args want n))
        ((= h "let") (rp-let m env args want n))
        ((= h "if") (rp-if m env args want n))
        ((= h "case") (rp-case m env args want n))
        ((= h "bind") (rp-bind m env args want n))
        ((= h "some") (rp-some m env args want n))
        ((= h "none") (rp-none want n))
        ((= h "prim") (rp-prim-call m env args want n))
        ((= h "ok") (rp-ok m env args want n))
        ((= h "err") (rp-err args want n))
        ((= h "try") (rp-try m env args want n))
        (else (rp-machine m env h args want n))))

(define (rp-seq m env args want n)
  (let ((s (rp-stmts m env args 1 "" n)))
    (let ((c (rp-lower m env (get args (len args)) want (get s 2))))
      (list (ro-cs (list "{ " (get s 1) (rp-unparen (get c 1)) " }")) (get c 2) (get c 3)))))
(define (rp-stmts m env args i acc n)
  (if (>= i (len args)) (list acc n)
      (let ((r (rp-want m env (get args i) "unit" n)))
        (rp-stmts m env args (+ i 1) (ro-cs (list acc (rp-unparen (get r 1)) ";")) (get r 3)))))

(define (rp-let m env args want n)
  (rp-arity args 2 "let")
  (let ((binding (ro-list (get args 1))))
    (let ((name (get binding 1)) (v (rp-lower m env (get binding 2) nil n)))
      (let ((f (rp-fresh name (get v 3))))
        (let ((body (rp-lower m (assoc env name (list (get f 1) (get v 2))) (get args 2) want (get f 2))))
          (list (ro-cs (list "{ let " (get f 1) " = " (rp-unparen (get v 1)) "; " (rp-unparen (get body 1)) " }")) (get body 2) (get body 3)))))))

; A condition's text with the lets it needs: one that holds a block is bound first (`let c = ...;`),
; the lint against blocks in an if condition; a plain one stays. (list PRE COND N).
(define (rp-hoist c n)
  (let ((u (rp-unparen c)))
    (if (> (len (text-split u ";")) 1)
        (let ((f (rp-fresh "c" n))) (list (ro-cs (list "let " (get f 1) " = " u "; ")) (get f 1) (get f 2)))
        (list "" u n))))
(define (rp-if m env args want n)
  (let ((c (rp-want m env (get args 1) "bool" n)))
    (let ((h (rp-hoist (get c 1) (get c 3))))
      (if (= (len args) 2)
          (let ((th (rp-want m env (get args 2) "unit" (get h 3))))
            (list (rp-if-text (get h 1) (get h 2) (rp-unparen (get th 1)) " {}") "unit" (get th 3)))
          (let ((th (rp-lower m env (get args 2) want (get h 3))))
            (let ((el (rp-want m env (get args 3) (get th 2) (get th 3))))
              (list (rp-if-text (get h 1) (get h 2) (rp-unparen (get th 1)) (ro-cs (list " { " (rp-unparen (get el 1)) " }"))) (get th 2) (get el 3))))))))
; `if COND { THEN } else ELSE`, in a block after its hoisted lets (PRE) when it has some.
(define (rp-if-text pre cond then els)
  (if (= pre "")
      (rp-p (ro-cs (list "if " cond " { " then " } else" els)))
      (ro-cs (list "{ " pre "if " cond " { " then " } else" els " }"))))

(define (rp-case m env args want n)
  (if (ro-nil? want) (fail "prim body: a case in a value position") #t)
  (let ((bind (get env (get args 1))))
    (if (or (ro-nil? bind) (not (= (get bind 2) "static"))) (fail "prim body: a case on a name that is not a static parameter") #t)
    (let ((r (rp-case-arms m env (ro-tail args 2) want n "")))
      (list (ro-cs (list "(match " (get bind 1) " { " (get r 1) " })")) want (get r 2)))))
(define (rp-case-arms m env arms want n acc)
  (if (> (len arms) 0)
      (let ((arm (ro-list (get arms 1))))
        (let ((pat (if (= (get arm 1) "else") "_" (rp-path (get arm 1)))))
          (let ((body (rp-want m env (get arm 2) want n)))
            (rp-case-arms m env (ro-tail arms 2) want (get body 3) (ro-cs (list acc pat " => { " (rp-unparen (get body 1)) " }, "))))))
      (list acc n)))

(define (rp-bind m env args want n)
  (if (ro-nil? want) (fail "prim body: a bind in a value position") #t)
  (rp-arity args 2 "bind")
  (let ((binding (ro-list (get args 1))))
    (let ((name (get binding 1)) (scrut (rp-want m env (get binding 2) "opt" n)))
      (let ((h (rp-hoist (get scrut 1) (get scrut 3))))
        (let ((f (rp-fresh name (get h 3))))
          (let ((inner (rp-some-arg (get args 2))))
            (let ((mapped (and (= want "opt") (not (ro-nil? inner)))))
              (let ((body (rp-want m (assoc env name (list (get f 1) "word")) (if mapped inner (get args 2)) (if mapped "word" want) (get f 2))))
                (list (ro-cs (list (if (= (get h 1) "") "(" "{ ") (get h 1) (rp-bind-test (get h 2) (get f 1) (rp-unparen (get body 1)) want mapped) (if (= (get h 1) "") ")" " }"))) want (get body 3))))))))))
; The argument of a body that is `(some x)`, else nil: a bind over it is a map, not an and_then.
(define (rp-some-arg f)
  (if (or (= (kind f) "string") (= (kind f) "int")) nil
      (let ((items (ro-list f))) (if (and (= (len items) 2) (= (get items 1) "some")) (get items 2) nil))))
; The bind's test on its scrutinee: a bool's match, an option's map or and_then.
(define (rp-bind-test scrut x body want mapped)
  (cond ((= want "bool") (ro-cs (list "match " scrut " { Some(" x ") => { " body " }, None => false, }")))
        (mapped (ro-cs (list (rp-p scrut) ".map(|" x "| " body ")")))
        ((or (= want "opt") (= want "opt2")) (ro-cs (list (rp-p scrut) ".and_then(|" x "| { " body " })")))
        (else (fail (.. "prim body: a bind in " want)))))

(define (rp-some m env args want n)
  (if (ro-nil? want) (fail "prim body: some in a value position") #t)
  (let ((k (len args)))
    (cond ((and (= want "bool") (= k 0)) (list "true" "bool" n))
          ((and (= want "opt") (= k 1))
           (let ((a (rp-want m env (get args 1) "word" n))) (list (ro-cs (list "Some(" (rp-unparen (get a 1)) ")")) "opt" (get a 3))))
          ((and (= want "opt2") (= k 2))
           (let ((a (rp-want m env (get args 1) "word" n)))
             (let ((b (rp-want m env (get args 2) "word" (get a 3))))
               (list (ro-cs (list "Some(" (rp-p (ro-cs (list (get a 1) "," (get b 1)))) ")")) "opt2" (get b 3)))))
          (else (fail (.. "prim body: some of " (.. (.. k "") (.. " arguments in " want))))))))

(define (rp-none want n)
  (cond ((= want "bool") (list "false" "bool" n))
        ((or (= want "opt") (= want "opt2")) (list "None" want n))
        (else (fail (.. "prim body: none in " want)))))

; A word-typed binary method call: ((a).method(b)), the arguments as the operation takes them.
(define (rp-method2 m env args method n)
  (rp-arity args 2 method)
  (let ((a (rp-want m env (get args 1) "word" n)))
    (let ((b (rp-want m env (get args 2) "word" (get a 3))))
      (list (rp-p (ro-cs (list (rp-p (get a 1)) "." method "(" (rp-unparen (get b 1)) ")"))) "word" (get b 3)))))

; A binary infix operation on two lowered operands of type ty: ((a) op (b)), of type rty.
(define (rp-infix m env args ty op rty n)
  (rp-arity args 2 op)
  (let ((a (rp-want m env (get args 1) ty n)))
    (let ((b (rp-want m env (get args 2) ty (get a 3))))
      (list (rp-p (ro-cs (list (rp-p (get a 1)) " " op " " (rp-p (get b 1))))) rty (get b 3)))))

; Machine forms (qc/ops/prims.qc lists them), each lowered to its Rust expression.
(define (rp-machine m env h args want n)
  (cond ((= h "iadd") (rp-method2 m env args "wrapping_add" n))
        ((= h "isub") (rp-method2 m env args "wrapping_sub" n))
        ((= h "imul") (rp-method2 m env args "wrapping_mul" n))
        ((= h "udiv") (rp-infix m env args "word" "/" "word" n))
        ((= h "band") (rp-infix m env args "word" "&" "word" n))
        ((= h "bor") (rp-infix m env args "word" "|" "word" n))
        ((= h "bxor") (rp-infix m env args "word" "^" "word" n))
        ((= h "ishl") (rp-shift m env args "wrapping_shl" n))
        ((= h "ushr") (rp-shift m env args "wrapping_shr" n))
        ((= h "sshr") (rp-signed m env args "sshr" n))
        ((= h "sdiv") (rp-signed m env args "sdiv" n))
        ((= h "srem") (rp-signed m env args "srem" n))
        ((= h "clz") (rp-arity args 1 h) (let ((a (rp-want m env (get args 1) "word" n))) (list (ro-cs (list (rp-p (ro-cs (list (rp-p (get a 1)) ".leading_zeros()"))) " as u64")) "word" (get a 3))))
        ((or (= h "iadd-ovf") (= h "isub-ovf")) (rp-ovf m env args (if (= h "iadd-ovf") "overflowing_add" "overflowing_sub") n))
        ((or (= h "eq") (= h "ne") (= h "ult") (= h "ugt") (= h "slt") (= h "sle")) (rp-compare m env args h n))
        ((or (= h "flt") (= h "fle") (= h "fne")) (rp-infix m env args "float" (cond ((= h "flt") "<") ((= h "fle") "<=") (else "!=")) "bool" n))
        ((or (= h "fadd") (= h "fsub") (= h "fmul") (= h "fdiv")) (rp-infix m env args "float" (cond ((= h "fadd") "+") ((= h "fsub") "-") ((= h "fmul") "*") (else "/")) "float" n))
        ((= h "fneg") (rp-arity args 1 h) (let ((a (rp-want m env (get args 1) "float" n))) (list (rp-p (ro-cs (list "-" (rp-p (get a 1))))) "float" (get a 3))))
        ((or (= h "ffloor") (= h "fsqrt")) (rp-float-method m env args (if (= h "ffloor") "floor" "sqrt") n))
        ((= h "and") (rp-infix m env args "bool" "&&" "bool" n))
        ((= h "or") (rp-infix m env args "bool" "||" "bool" n))
        ((= h "not") (rp-arity args 1 h) (let ((a (rp-want m env (get args 1) "bool" n))) (list (rp-p (ro-cs (list "!" (rp-p (get a 1))))) "bool" (get a 3))))
        ((= h "select") (rp-select m env args n))
        ((= h "word") (rp-arity args 1 h) (let ((a (rp-want m env (get args 1) "bool" n))) (list (ro-cs (list (rp-p (get a 1)) " as u64")) "word" (get a 3))))
        ((= h "f64") (rp-arity args 1 h) (let ((a (rp-want m env (get args 1) "word" n))) (list (ro-cs (list "f64::from_bits" (rp-p (get a 1)))) "float" (get a 3))))
        ((= h "bits") (rp-arity args 1 h) (let ((a (rp-want m env (get args 1) "float" n))) (list (rp-p (ro-cs (list (rp-p (get a 1)) ".to_bits()"))) "word" (get a 3))))
        ((= h "sitof") (rp-arity args 1 h) (let ((a (rp-want m env (get args 1) "word" n))) (list (ro-cs (list (rp-p (ro-cs (list (rp-p (get a 1)) " as i64"))) " as f64")) "float" (get a 3))))
        ((= h "ftoi") (rp-arity args 1 h) (let ((a (rp-want m env (get args 1) "float" n))) (list (ro-cs (list (rp-p (ro-cs (list (rp-p (get a 1)) " as i64"))) " as u64")) "word" (get a 3))))
        ((or (= h "load") (= h "frozen")) (rp-load m env args n))
        ((= h "load32") (rp-arity args 1 h) (let ((a (rp-want m (rp-in-unsafe env) (get args 1) "word" n))) (list (rp-p (ro-cs (list (rp-p (rp-access env (ro-cs (list "*" (rp-p (rp-cast-ptr (get a 1) "*const u32")))))) " as u64"))) "word" (get a 3))))
        ((or (= h "store") (= h "store32")) (rp-store m env args (= h "store") n))
        ((or (= h "fill") (= h "copy")) (rp-block-loop m env args (= h "fill") n))
        ((= h "offset-of") (rp-arity args 2 h) (list (ro-cs (list (rp-p (ro-cs (list "std::mem::offset_of!(" (rp-path (get args 1)) ", " (get args 2) ")"))) " as u64")) "word" n))
        ((= h "size-of") (rp-arity args 1 h) (list (ro-cs (list (rp-p (ro-cs (list "std::mem::size_of::<" (rp-path (get args 1)) ">()"))) " as u64")) "word" n))
        ((ro-nil? (get (get m "words") h)) (fail (.. "prim body: no machine form or defword " h)))
        (else (rp-apply m env (get (get (get m "words") h) 1) (get (get (get m "words") h) 2) args want n))))

; A shift: ((a).method((b) as u32)).
(define (rp-shift m env args method n)
  (rp-arity args 2 method)
  (let ((a (rp-want m env (get args 1) "word" n)))
    (let ((b (rp-want m env (get args 2) "word" (get a 3))))
      (list (rp-p (ro-cs (list (rp-p (get a 1)) "." method "(" (rp-p (get b 1)) " as u32)"))) "word" (get b 3)))))

; A signed operation: the operands as i64, the result as a word: ((((a) as i64).method(...)) as u64).
(define (rp-signed m env args h n)
  (rp-arity args 2 h)
  (let ((a (rp-want m env (get args 1) "word" n)))
    (let ((b (rp-want m env (get args 2) "word" (get a 3))))
      (let ((sa (ro-cs (list (rp-p (get a 1)) " as i64"))) (sb (ro-cs (list (rp-p (get b 1)) " as i64"))))
        (let ((call (cond ((= h "sshr") (ro-cs (list (rp-p sa) ".wrapping_shr(" (rp-p (get b 1)) " as u32)")))
                          ((= h "sdiv") (ro-cs (list (rp-p sa) ".wrapping_div(" sb ")")))
                          (else (ro-cs (list (rp-p sa) ".wrapping_rem(" sb ")"))))))
          (list (rp-p (ro-cs (list (rp-p call) " as u64"))) "word" (get b 3)))))))

; Overflow: the wrapped result's overflow flag, a bool, on the operands as i64.
(define (rp-ovf m env args method n)
  (rp-arity args 2 method)
  (let ((a (rp-want m env (get args 1) "word" n)))
    (let ((b (rp-want m env (get args 2) "word" (get a 3))))
      (let ((sa (ro-cs (list (rp-p (get a 1)) " as i64"))) (sb (ro-cs (list (rp-p (get b 1)) " as i64"))))
        (list (rp-p (ro-cs (list (rp-p sa) "." method "(" sb ").1"))) "bool" (get b 3))))))

; A comparison of words; the signed ones compare the operands as i64.
(define (rp-compare m env args h n)
  (rp-arity args 2 h)
  (let ((a (rp-want m env (get args 1) "word" n)))
    (let ((b (rp-want m env (get args 2) "word" (get a 3))))
      (let ((signed (or (= h "slt") (= h "sle"))))
        (let ((op (cond ((= h "eq") "==") ((= h "ne") "!=") ((or (= h "ult") (= h "slt")) "<") ((= h "ugt") ">") (else "<="))))
          (let ((x (if signed (ro-cs (list (rp-p (get a 1)) " as i64")) (get a 1))) (y (if signed (ro-cs (list (rp-p (get b 1)) " as i64")) (get b 1))))
            (list (rp-p (ro-cs (list (rp-p x) " " op " " (rp-p y)))) "bool" (get b 3))))))))

(define (rp-float-method m env args method n)
  (rp-arity args 1 method)
  (let ((a (rp-want m env (get args 1) "float" n)))
    (list (rp-p (ro-cs (list (rp-p (get a 1)) "." method "()"))) "float" (get a 3))))

(define (rp-select m env args n)
  (rp-arity args 3 "select")
  (let ((c (rp-want m env (get args 1) "bool" n)))
    (let ((h (rp-hoist (get c 1) (get c 3))))
      (let ((a (rp-want m env (get args 2) "word" (get h 3))))
        (let ((b (rp-want m env (get args 3) "word" (get a 3))))
          (list (rp-if-text (get h 1) (get h 2) (rp-unparen (get a 1)) (ro-cs (list " { " (rp-unparen (get b 1)) " }"))) "word" (get b 3)))))))

; A raw-pointer access is an `unsafe` block, unless the expression already sits in one (its operands
; then sit in that block too, so they are lowered in it).
(define (rp-unsafe? env) (not (ro-nil? (get env "#unsafe"))))
(define (rp-in-unsafe env) (assoc env "#unsafe" #t))
(define (rp-access e body)
  (if (rp-unsafe? e) body (ro-cs (list "unsafe { " body " }"))))

(define (rp-load m env args n)
  (rp-arity args 1 "load")
  (let ((a (rp-want m (rp-in-unsafe env) (get args 1) "word" n)))
    (list (rp-access env (ro-cs (list "*" (rp-p (rp-cast-ptr (get a 1) "*const u64"))))) "word" (get a 3))))

(define (rp-store m env args word n)
  (rp-arity args 2 "store")
  (let ((a (rp-want m (rp-in-unsafe env) (get args 1) "word" n)))
    (let ((v (rp-want m (rp-in-unsafe env) (get args 2) "word" (get a 3))))
      (if word
          (list (rp-access env (ro-cs (list "*" (rp-p (rp-cast-ptr (get a 1) "*mut u64")) " = " (rp-unparen (get v 1)) ";"))) "unit" (get v 3))
          (list (rp-access env (ro-cs (list "*" (rp-p (rp-cast-ptr (get a 1) "*mut u32")) " = " (rp-p (get v 1)) " as u32;"))) "unit" (get v 3))))))

; fill (address, count, word) and copy (to, from, count): a forward word loop, inline for LLVM.
(define (rp-block-loop m env args fill n)
  (rp-arity args 3 "fill")
  (let ((x0 (rp-want m env (get args 1) "word" n)))
    (let ((x1 (rp-want m env (get args 2) "word" (get x0 3))))
      (let ((x2 (rp-want m env (get args 3) "word" (get x1 3))))
        (let ((a (get x0 1)) (b (if fill (get x2 1) (get x1 1))) (cnt (if fill (get x1 1) (get x2 1))))
          (let ((d (rp-fresh "dst" (get x2 3))))
            (let ((c (rp-fresh "count" (get d 2))))
              (let ((k (rp-fresh "k" (get c 2))))
                (let ((lets0 (ro-cs (list "let " (get d 1) " = " (rp-cast-ptr a "*mut u64") "; let " (get c 1) " = " (rp-p cnt) " as usize; "))))
                  (let ((step (if fill
                                  (let ((w (rp-fresh "w" (get k 2))))
                                    (list (ro-cs (list "let " (get w 1) " = " (rp-unparen b) "; ")) (ro-cs (list "*" (get d 1) ".add(" (get k 1) ") = " (get w 1) ";")) (get w 2)))
                                  (let ((s (rp-fresh "src" (get k 2))))
                                    (list (ro-cs (list "let " (get s 1) " = " (rp-cast-ptr b "*const u64") "; ")) (ro-cs (list "*" (get d 1) ".add(" (get k 1) ") = *" (get s 1) ".add(" (get k 1) ");")) (get s 2))))))
                    (list (ro-cs (list "{ " lets0 (get step 1) " for " (get k 1) " in 0usize.." (get c 1) " { unsafe { " (get step 2) " } } }")) "unit" (get step 3))))))))))))

; A function's application to its arguments: its parameters bound to them (a symbol argument aliases
; the caller's name; any other argument is let-bound once, in order).
(define (rp-apply m env params body args want n)
  (if (not (= (len params) (len args))) (fail "prim body: a use has the wrong number of arguments") #t)
  (let ((r (rp-bind-args m env params args 1 (if (rp-unsafe? env) (rp-in-unsafe (table)) (table)) "" n)))
    (let ((out (rp-lower m (get r 1) body want (get r 3))))
      (list (if (= (get r 2) "") (get out 1) (ro-cs (list "{ " (get r 2) (rp-unparen (get out 1)) " }"))) (get out 2) (get out 3)))))
(define (rp-bind-args m env params args i inner lets n)
  (if (> i (len params)) (list inner lets n)
      (let ((arg (get args i)))
        (if (and (= (kind arg) "string") (not (ro-nil? (get env arg))))
            (rp-bind-args m env params args (+ i 1) (assoc inner (get params i) (get env arg)) lets n)
            (let ((v (rp-lower m env arg nil n)))
              (let ((f (rp-fresh (get params i) (get v 3))))
                (rp-bind-args m env params args (+ i 1) (assoc inner (get params i) (list (get f 1) (get v 2)))
                              (ro-cs (list lets "let " (get f 1) " = " (rp-unparen (get v 1)) "; ")) (get f 2))))))))

; A prim use: its body unfolded, else its Rust function called with its arguments as their signature
; types them.
(define (rp-prim-call m env args want n)
  (let ((name (get args 1)) (prim (get (get m "prims") (get args 1))))
    (if (ro-nil? prim) (fail (.. "prim body: no prim " name)) #t)
    (if (rp-try-prim? prim) (fail (.. "prim body: try prim " (.. name " is called through try"))) #t)
    (if (not (ro-nil? (get prim "body")))
        (rp-apply m env (get (get prim "body") 1) (get (get prim "body") 2) (ro-tail args 2) want n)
        (rp-call m env prim (ro-tail args 2) n))))
(define (rp-call m env prim args n)
  (if (not (get prim "sig")) (fail (.. "prim body: " (.. (get prim "path") " has no signature to call"))) #t)
  (let ((sparams (get prim "params")) (ret (get prim "ret")))
    (if (not (= (len sparams) (len args))) (fail (.. "prim body: " (.. (get prim "path") " takes the wrong number of arguments"))) #t)
    (let ((r (rp-call-args m env sparams args 1 "" n)))
      (let ((call (ro-cs (list (rp-path (get prim "path")) (rp-p (get r 1))))))
        (if (= (rp-body-ty ret) "word")
            (list (rp-to-word ret call) "word" (get r 2))
            (list call (rp-body-ty ret) (get r 2)))))))
; ---- results: a try body returns a Result, its payload typed as the signature names it (`res`). ----

; A try prim (kind try or try-act) returns a Result: its body (or its Rust function) is a `coded_prim!`
; whose typed entry `NAME_typed` returns the Result, and whose extern entry returns the Coded.
(define (rp-try-prim? p) (and (not (ro-nil? p)) (or (= (get p "kind") "try") (= (get p "kind") "try-act"))))
(define (rp-prim-of m name)
  (let ((p (get (get m "prims") name))) (if (ro-nil? p) (fail (.. "prim body: no prim " name)) p)))
; The typed entry of a try prim applied to args: its Result, as the Rust call (list TEXT N).
(define (rp-typed-call m env p args n)
  (let ((sparams (get p "params")))
    (if (not (= (len sparams) (len args))) (fail (.. "prim body: " (.. (get p "path") " takes the wrong number of arguments"))) #t)
    (let ((r (rp-call-args m env sparams args 1 "" n)))
      (list (.. (rp-path (get p "path")) (.. "_typed" (rp-p (get r 1)))) (get r 2)))))
; (try (prim NAME ARG...)): in a result body the Result is the body's own (`res`); elsewhere it is
; unwrapped with `?`, its payload of the body type of the signature's result.
(define (rp-try m env args want n)
  (rp-arity args 1 "try")
  (let ((e (get args 1)))
    (if (not (ro-head-is? e "prim")) (fail "prim body: try takes a prim call") #t)
    (let ((p (rp-prim-of m (get e 2))))
      (if (not (rp-try-prim? p)) (fail (.. "prim body: try takes a try prim, not " (get e 2))) #t)
      (let ((c (rp-typed-call m env p (ro-tail e 3) n)) (ret (get p "ret")))
        (cond ((= want "res") (list (get c 1) "res" (get c 2)))
              ((= (rp-body-ty ret) "word") (list (rp-to-word ret (rp-p (ro-cs (list (rp-p (get c 1)) "?")))) "word" (get c 2)))
              (else (list (ro-cs (list (rp-p (get c 1)) "?")) (rp-body-ty ret) (get c 2))))))))
; (ok E) with a payload E (none for a unit result): Ok, the payload as the signature's type.
(define (rp-ok m env args want n)
  (if (not (= want "res")) (fail "prim body: ok outside a result body") #t)
  (let ((p (get env "#res")))
    (cond ((= p "unit")
           (if (= (len args) 0)
               (list "Ok(())" "res" n)
               (let ((e (rp-want m env (get args 1) "unit" n)))
                 (list (ro-cs (list "{ " (rp-unparen (get e 1)) "; Ok(()) }")) "res" (get e 3)))))
          (else
           (rp-arity args 1 "ok")
           (let ((e (rp-want m env (get args 1) (rp-body-ty p) n)))
             (list (ro-cs (list "Ok(" (if (= p "value") (rp-from-word "value" (rp-unparen (get e 1))) (rp-unparen (get e 1))) ")")) "res" (get e 3)))))))
(define (rp-err args want n)
  (if (not (= want "res")) (fail "prim body: err outside a result body") #t)
  (rp-arity args 0 "err")
  (list "Err(())" "res" n))

; The Rust arguments of a call: a static one as it is, any other as a word crossing to its type.
(define (rp-call-args m env sparams args i acc n)
  (if (> i (len sparams)) (list acc n)
      (let ((sym (get sparams i)))
        (let ((r (if (rp-static? sym) (rp-lower m env (get args i) nil n) (rp-want m env (get args i) "word" n))))
          (let ((text (if (rp-static? sym) (get r 1) (rp-from-word sym (get r 1)))))
            (rp-call-args m env sparams args (+ i 1) (if (= i 1) (rp-unparen text) (ro-cs (list acc "," (rp-unparen text)))) (get r 3)))))))

; A function of the primitives: `#[inline(always)] pub(crate) fn NAME(...) -> RET`, in `impl Value` or
; `impl Vm` for a `Value::NAME` or `Vm::NAME` path (its first parameter the receiver). Returns (list TEXT N).
(define (rp-prim-fn m name prim n)
  (let ((body (get prim "body")))
    (if (or (ro-nil? body) (not (get prim "sig"))) (fail (.. "prim fn: " (.. name " has no body or no signature"))) #t)
    (let ((params (get body 1)) (sparams (get prim "params")) (sret (get prim "ret")))
      (if (not (= (len params) (len sparams))) (fail (.. "prim fn: " (.. name " has the wrong number of parameters"))) #t)
      (let ((segs (rp-split (get prim "path"))))
        (let ((ty (cond ((and (= (len segs) 2) (= (get segs 1) "prim")) nil)
                        ((and (= (len segs) 2) (or (= (get segs 1) "Value") (= (get segs 1) "Vm"))) (get segs 1))
                        (else (fail (.. "prim fn: " (.. name " names a path that is not prim::NAME, Value::NAME or Vm::NAME")))))))
          (let ((st (rp-fn-params m (get body 2) params sparams 1 ty (table) "" "" nil n)))
            (let ((decl (get st 1)) (lets (get st 2)) (recv (get st 4)) (fn-n (get st 5)))
              (let ((coded (ro-opt? sret)) (try (rp-try-prim? prim)))
                (let ((decl2 decl))
                  (let ((decl3 (ro-cs (list (if (ro-nil? recv) "" (ro-cs (list recv ","))) decl2))))
                    (let ((r (if try
                                 (if (ro-nil? ty) (fail (.. "prim fn: try " (.. name " is not a Vm method")))
                                     (rp-lower m (assoc (get st 3) "#res" sret) (get body 2) "res" fn-n))
                                 (rp-lower m (get st 3) (get body 2) (rp-body-ty sret) fn-n))))
                      (let ((out (if try (get r 1) (rp-fn-out (get prim "kind") sret (get r 1)))))
                        (let ((text (if try
                                        (ro-cs (list "crate::vm::abi::coded_prim! { fn " (get segs (len segs)) " => " (get segs (len segs)) "_typed("
                                                     decl3 ") -> Result<" (ro-rust-ty sret) ", ()> { " lets (rp-unparen out) " } }"))
                                        (ro-cs (list "#[inline(always)] pub(crate) fn " (get segs (len segs)) "(" decl3 ")"
                                                     (cond (coded " -> crate::vm::abi::Coded") ((= sret "unit") "") (else (.. " -> " (ro-rust-ty sret)))) " { " lets (rp-unparen out) " }")))))
                          (list (rp-wrap ty text) (get r 3)))))))))))))))

; A printed function's result: a coded result (an Option or a Result) is its `Coded`; the others are
; the word of the result's type. A frame's base is the running frame's, so a `next` is its pc alone.
(define (rp-fn-out kind sret code)
  (cond ((= sret "opt-next")
           (ro-cs (list "crate::vm::abi::Wire::coded(" (rp-p code) ".map(|(a, _)| " (rp-from-word "code" "a") "))")))
          ((and (ro-opt? sret) (= (ro-strip sret) "value")) (ro-cs (list "crate::vm::abi::Wire::coded(" (rp-p code) ".map(crate::value::Value))")))
          ((ro-opt? sret)
           (ro-cs (list "crate::vm::abi::Wire::coded(" (rp-p code) ".map(|w| " (rp-from-word (ro-strip sret) "w") "))")))
          ((or (= sret "bool") (= sret "unit")) code)
          (else (rp-from-word sret code))))

(define (rp-wrap ty text)
  (cond ((ro-nil? ty) text)
        ((= ty "Value") (ro-cs (list "impl crate::value::Value { " text " }")))
        (else (ro-cs (list "impl crate::vm::Vm { " text " }")))))

; The parameters of a printed function: the receiver's let, then each parameter, a static one bound as
; it is and any other let-bound to its word. A let is printed only when the body names its parameter (an
; unused one would be an unused variable); the name is numbered either way. The state is
; (list decl lets env recv n).
(define (rp-mentions? e name)
  (cond ((= (kind e) "string") (= e name))
        ((= (kind e) "table") (rp-mentions-in e name 1))
        (else #f)))
(define (rp-mentions-in xs name i)
  (if (> i (len xs)) #f (if (rp-mentions? (get xs i) name) #t (rp-mentions-in xs name (+ i 1)))))
(define (rp-let-if used text lets) (if used (ro-cs (list lets text)) lets))

(define (rp-fn-params m expr params sparams i ty env decl lets recv n)
  (if (> i (len params)) (list decl lets env recv n)
      (let ((pname (get params i)) (sym (get sparams i)))
        (cond ((and (= i 1) (not (ro-nil? ty)))
               (if (not (= (= ty "Vm") (= sym "vm"))) (fail (.. "prim fn: receiver of " (.. ty " has the wrong type"))) #t)
               (let ((f (rp-fresh pname n)))
                 (rp-fn-params m expr params sparams (+ i 1) ty (assoc env pname (list (get f 1) "word")) decl
                               (rp-let-if (rp-mentions? expr pname) (ro-cs (list "let " (get f 1) " = " (rp-to-word sym "self") "; ")) lets)
                               (if (= ty "Vm") "&mut self" "self") (get f 2))))
              ((rp-static? sym)
               (rp-fn-params m expr params sparams (+ i 1) ty (assoc env pname (list pname "static"))
                             (rp-decl decl pname sym expr) lets recv n))
              (else
               (let ((f (rp-fresh pname n)))
                 (rp-fn-params m expr params sparams (+ i 1) ty (assoc env pname (list (get f 1) "word"))
                               (rp-decl decl pname sym expr)
                               (rp-let-if (rp-mentions? expr pname) (ro-cs (list "let " (get f 1) " = " (rp-to-word sym pname) "; ")) lets)
                               recv (get f 2))))))))
; A parameter the body does not name is `_`-prefixed (an unused one warns).
(define (rp-decl decl pname sym expr)
  (ro-cs (list decl (if (= decl "") "" ",") (if (rp-mentions? expr pname) pname (.. "_" pname)) ": " (ro-rust-ty sym))))

; The bodied prims, by name (the declaration order, without repeats, sorted as the printer sorts them).
(define (rp-bodied m names i out)
  (if (> i (len names)) out
      (rp-bodied m names (+ i 1) (if (ro-nil? (get (get (get m "prims") (get names i)) "body")) out (conj out (get names i))))))

; The primitives' functions, in name order, as text.
(define (rust-prims forms)
  (let ((m (ro-model forms)))
    (let ((names (ro-sorted (rp-bodied m (get m "prim-names") 1 (list)) ro-key)))
      (get (rp-prims-from m names 1 "" 0) 1))))
(define (rp-prims-from m names i acc n)
  (if (> i (len names)) (list acc n)
      (let ((r (rp-prim-fn m (get names i) (get (get m "prims") (get names i)) n)))
        (rp-prims-from m names (+ i 1) (ro-cs (list acc (get r 1))) (get r 2)))))
