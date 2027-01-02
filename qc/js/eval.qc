;; Directness needs both an identifier reference and the intrinsic function.
;; The call has evaluated its arguments before either case is chosen.
(apart (js-direct (f val) (l val)) val
  (let (callee (list-at l 0) env (list-at l 1))
    (if (= callee (loadv ROOTS R-EVAL)) (js-evaluate (lua-pick l 2) env)
      (do (list-put l 1 (val 0)) (lua-call-list callee (lua-rest l 1))))))
(apart (js-eval (f val) (self val) (x val)) val (js-evaluate x (val 0)))
(rare (js-evaluate (x val) (scope val)) val
  (if (not (str? x)) x
    (let (env (if scope scope (new-table)) name (loadv ROOTS R-CHUNK)
          r (do (only-at-run) (store8 ROOTS R-EVALUATING env) (read-text (flat x) (str-text "=eval"))))
      (store8 ROOTS R-EVALUATING 0) (store8 ROOTS R-CHUNK name)
      (if (= (list-count r) 1) (lua-one-1 (list-at r 0) env)
        (thrown (js-error-object (loadv ROOTS R-SYNTAX-PROTO) (list-at r 1)))))))

;; Only a possible direct eval can name every visible local. Use the same
;; cells as closures, including writes performed after the call returns.
(def (eval-here? (x val)) (and (comes? '(') (= x (name-of "eval"))))
(rare (eval-begins callee)
  (let (from (call-begins (constant (reg) (make-closure js-direct 1 0)) callee)
        env (table-row) mark (g F-FREE) self (name-of "this") args (name-of "arguments"))
    (arg! env)
    (if (load8 JS-STRICT 0) (emit lua-field (constant (reg) (val TRUE)) env (name-reg env (name-of ""))))
    ;; The private scope uses a non-name key for the attributes of captured cells.
    (rec go (i 1 fixed 0)
      (if (< i (g LOCAL-TOP))
        (let (name (loadv (local i) 0) visible (and (str? name) (load2 (local i) 12) (= (find name) i))
              status (if visible (load1 (local i) 14) 0)
              fixed (if (and status (not fixed))
                      (let (t (table-row)) (emit lua-field t env (constant (reg) (int-word -1))) t) fixed))
          (if status (emit lua-field (constant (reg) (int-word status)) fixed (name-reg fixed name)))
          (if visible
            (let (special (or (= name self) (= name args)))
              (if (and (= name args) (g F-MANY)) (remark i WHOLE))
              (if (not special) (remark i CELL))
              (let (v (catch-word i))
                (emit lua-field (if (and special (not (cell? i))) (emit-op lua-cell v 0 -1) v) env (name-reg env name)))))
          (s F-FREE (if fixed (+ fixed 1) mark)) (go (+ i 1) fixed))))
    from))
;; A function constructor gives the byte position at which the body must begin.
;; Its parameters and body cannot supply each other's delimiters.
(def (dynamic-function?) (int? (loadv ROOTS R-EVALUATING)))
(def (eval-env) val (if (dynamic-function?) (val 0) (loadv ROOTS R-EVALUATING)))
(def (dynamic-boundary) (if (!= (js-here) (int-of (loadv ROOTS R-EVALUATING))) (syntax "invalid parameter list")))
(rare (js-new-function (f val) (l val)) val
  (let (last (- (list-count l) 1)
        head (rec go (i 1 s (append-all (text-buffer) (str-text "function anonymous(")))
               (if (>= i last) (append-all s (str-text "\n) "))
                 (go (+ i 1) (append-all (if (= i 1) s (append-byte s 44)) (js-text (list-at l i) 0)))))
        at (str-len head) body (if (> last 0) (js-text (list-at l last) 0) (empty-str))
        text (append-all (append-byte (append-byte head 123) 10) body)
        made (js-evaluate (text-done (append-byte (append-byte text 10) 125)) (int-word at)))
    (raw-set (js-home made) (name-of "name") (name-of "anonymous")) made))
(def (eval-strict?) (and (eval-env) (field-get (eval-env) (name-of ""))))
(def (eval-local? (name val))
  (or (load8 JS-STRICT 0)
    (and (field-get (eval-env) (name-of "this")) (not (field-get (eval-env) name)))))
;; The script receives the captured cells as its single argument. Each
;; imported name is already a cell, so it needs no initializer or copy.
(rare (eval-locals)
  (let (env (eval-env) fixed (raw-get env (int-word -1)) l (layout-of env) table (emit-op lua-first (g F-MANY) 0 -1))
    (rec go (j 0)
      (if (< j (keys-count l))
        (let (name (at (keys-of l) j))
          (if (and (str? name) (str-len name) (< (find name) 0))
            (let (r (name-reg table name) i (new-local name r))
              (if fixed (let (status (field-get fixed name)) (if status (store1 (local i) 14 (int-of status)))))
              (store1 (capture-flag i) 0 CELL)
              (emit lua-index r table r)))
          (go (+ j 1)))))
    (s F-MANY 0)
    (s F-ABOUT (constant (reg) (val 0)))
    (s F-FRESH (g F-FREE))))
(def (eval-statement?) (and (eval-env) (= (g F-FRAME) 0)))
(def (eval-completion) (single (g F-ABOUT)))
(def (eval-over) (if (eval-env) (emit O-RET 0 (g F-ABOUT) 0)))

(apart (js-empty-function (f val)) val (val 0))
