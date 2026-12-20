; rust-facts.qc: what the native compiler proves about a program before printing it as Rust
; (src/qc/rust_ops.rs `analyze`, which `qx gen` runs for each native module). `(rust-facts forms prims ops)`
; takes the program's expanded top-level forms (a Block list), its primitives' names and its
; operators' head names (symbol lists), and returns [events, functions, literals, single]:
;   events: a cons list (latest first; a cell is [x, rest], the last rest nil) of the walk's facts,
;     each a table: ["cap" b] a binding captured, ["asg" b] a binding assigned, ["lcap" f b] function
;     f captures binding b, ["def" name] a global defined, ["unb" name] a global assigned,
;     ["multi"] the program passes multiple values;
;   functions: each fixed top-level function as [name, function, arity];
;   literals: each fixed top-level literal as [name, form index];
;   single: the top-level functions that return one value on every path (a name may be listed twice).
; Bindings and functions count from 0 in source pre-order, as the emitter numbers them. The walk
; threads its state through each call (QuenchCode is pure): a state table S, and each walk returns the
; state it leaves. src/qc/rust_ops.rs reads the result and makes the emitter's indexes.

; ---- sets, cons cells and the state ----

; A set of names: each name maps to true.
(define (rf-set xs) (rf-set-from xs 1 (table)))
(define (rf-set-from xs i t) (if (> i (len xs)) t (rf-set-from xs (+ i 1) (assoc t (get xs i) #t))))

; A cons cell: x, then the rest xs (nil when none).
(define (rf-cons x xs) (if (= xs nil) (list x) (list x xs)))

; The heads that call nothing themselves (besides the operators).
(define RF-QUIET (rf-set (list "quote" "define" "defnative" "fn" "let" "if" "cond" "and" "or" "do" "set!" "while" "for" "forin" "break" "label" "goto" "at" "let-values" "set-values!" "nargs" "get-va" "..." "get" "put!" "list" "list*" "table" ".." "return")))
(define RF-MULTI-SET (rf-set (list "..." "return" "return*" "call*" "list*" "let-values" "set-values!")))

; The state: nb (bindings so far), nl (functions so far), depth, env (the scopes, innermost first, each
; (name binding depth)), lams (the functions being walked, innermost first, each (function depth)),
; ev (the events), tops (each top-level form's first function index, in order).
(define (rf-state) (assoc (assoc (assoc (assoc (table) "nb" 0) "nl" 0) "depth" 0) "tops" (table)))

(define (rf-ev S ev) (assoc S "ev" (rf-cons ev (get S "ev"))))

(define (rf-list? e) (= (kind e) "table"))
(define (rf-sym? e) (= (kind e) "string"))
(define (rf-form? e) (and (rf-list? e) (> (len e) 0) (rf-sym? (get e 1))))
(define (rf-fn? e) (and (rf-form? e) (= (get e 1) "fn") (>= (len e) 2) (rf-list? (get e 2))))
(define (rf-define? e) (and (rf-form? e) (or (= (get e 1) "define") (= (get e 1) "defnative"))))

; A literal: a number, a boolean, or a quoted symbol or string.
(define (rf-literal? t)
  (or (= (kind t) "int") (= (kind t) "float") (= (kind t) "boolean")
      (and (rf-list? t) (= (len t) 2) (= (get t 1) "quote") (rf-sym? (get t 2)))))

; ---- scopes and references ----

; A binding: the next id, and a scope entry when its name is a symbol.
(define (rf-declare S name)
  (let ((b (get S "nb")) (env (get S "env")))
    (assoc (assoc S "nb" (+ b 1)) "env"
      (if (rf-sym? name) (rf-cons (list name b (get S "depth")) env) env))))

(define (rf-declare-from S xs i)
  (if (> i (len xs)) S (rf-declare-from (rf-declare S (get xs i)) xs (+ i 1))))

; The innermost scope entry of name, or nil.
(define (rf-lookup env name)
  (cond ((= env nil) nil)
        ((= (get (get env 1) 1) name) (get env 1))
        (else (rf-lookup (get env 2) name))))

(define (rf-bound? S name) (not (= (rf-lookup (get S "env") name) nil)))

; The names declared from index i of list names (when it is one), then body walked from bi, in one
; scope: the scope ends with the state's env restored.
(define (rf-scope S names i body bi)
  (let ((kept (get S "env")))
    (let ((S1 (if (rf-list? names) (rf-declare-from S names i) S)))
      (assoc (rf-walk-from S1 body bi) "env" kept))))

; A reference to name: a binding captured by the functions deeper than its declaration, or a global.
(define (rf-ref S name assign)
  (let ((entry (rf-lookup (get S "env") name)))
    (if (= entry nil)
        (if assign (rf-ev S (list "unb" name)) S)
        (let ((b (get entry 2)) (d (get entry 3)))
          (let ((S1 (if assign (rf-ev S (list "asg" b)) S)))
            (if (< d (get S1 "depth")) (rf-capture S1 b d) S1))))))

; The functions in the stack deeper than d capture binding b.
(define (rf-capture S b d) (rf-capture-from S (get S "lams") b d))
(define (rf-capture-from S lams b d)
  (if (= lams nil)
      S
      (let ((f (get lams 1)))
        (rf-capture-from (if (> (get f 2) d) (rf-ev S (list "lcap" (get f 1) b)) S) (get lams 2) b d))))

(define (rf-count S name) (if (rf-sym? name) (rf-ev S (list "def" name)) S))

; The index of a function's last parameter, less the vararg marker: its parameters are items pi..end.
(define (rf-params-end plist pi)
  (let ((end (len plist)))
    (if (and (>= end pi) (= (get plist end) "...")) (- end 1) end)))

; A function over parameters plist (from pi) and body (from bi).
(define (rf-lambda S plist pi body bi)
  (let ((l (get S "nl")) (kept (get S "env")) (depth (get S "depth")) (lams (get S "lams")) (end (rf-params-end plist pi)))
    (let ((S1 (assoc (assoc (assoc S "nl" (+ l 1)) "depth" (+ depth 1)) "lams" (rf-cons (list l (+ depth 1)) lams))))
      (let ((S2 (rf-declare-range S1 plist pi end)))
        (let ((S3 (rf-walk-from S2 body bi)))
          (assoc (assoc (assoc S3 "env" kept) "depth" depth) "lams" lams))))))

(define (rf-declare-range S plist i end)
  (if (> i end) S (rf-declare-range (rf-declare S (get plist i)) plist (+ i 1) end)))

; ---- the walk ----

(define (rf-let-binding S bd)
  (if (and (rf-list? bd) (= (len bd) 2))
      (let ((name (get bd 1)) (init (get bd 2)))
        (if (rf-fn? init)
            (let ((b (get S "nb")))
              (rf-walk (rf-ev (rf-declare S name) (list "asg" b)) init))
            (rf-declare (rf-walk S init) name)))
      S))

(define (rf-let-from S bindings k)
  (if (> k (len bindings)) S (rf-let-from (rf-let-binding S (get bindings k)) bindings (+ k 1))))

; (let (bindings...) body...): the bindings in order, then the body, in one scope.
(define (rf-let S bindings body bi)
  (let ((kept (get S "env")))
    (assoc (rf-walk-from (rf-let-from S bindings 1) body bi) "env" kept)))

(define (rf-assign-from S names k)
  (if (> k (len names)) S (rf-assign-from (if (rf-sym? (get names k)) (rf-ref S (get names k) #t) S) names (+ k 1))))

(define (rf-multi-form? e)
  (let ((s (get e 1)))
    (and (get RF-MULTI-SET s) (not (and (= s "return") (= (len e) 2))))))

; The forms that bind, assign or quote, walked by their own rules: the state after them, or nil when
; e is none of those.
(define (rf-special S e)
  (let ((s (get e 1)) (n (len e)) (first (get e 2)))
    (cond ((or (= s "quote") (= s "label") (= s "goto")) S)
          ((and (or (= s "define") (= s "defnative")) (>= n 2) (rf-list? first))
           (rf-lambda (rf-count S (get first 1)) first 2 e 3))
          ((and (= s "define") (= n 3) (not (rf-list? first)))
           (rf-walk (rf-count S first) (get e 3)))
          ((and (= s "fn") (>= n 2) (rf-list? first)) (rf-lambda S first 1 e 3))
          ((and (= s "let") (>= n 2) (rf-list? first)) (rf-let S first e 3))
          ((and (= s "set!") (= n 3) (rf-sym? first)) (rf-ref (rf-walk S (get e 3)) first #t))
          ((and (= s "set-values!") (= n 3) (rf-list? first)) (rf-assign-from (rf-walk S (get e 3)) first 1))
          ((and (= s "let-values") (>= n 2) (rf-list? first) (= (len first) 2))
           (rf-scope (rf-walk S (get first 2)) (get first 1) 1 e 3))
          ((and (= s "forin") (>= n 3) (rf-list? first))
           (let ((triple (get e 3)))
             (rf-scope (if (rf-list? triple) (rf-walk-from S triple 1) (rf-walk S triple)) first 1 e 4)))
          ((and (= s "for") (>= n 2) (rf-list? first) (>= (len first) 1))
           (rf-scope (rf-walk-from S first 2) (list (get first 1)) 1 e 3))
          (else nil))))

(define (rf-walk-from S xs i)
  (if (> i (len xs)) S (rf-walk-from (rf-walk S (get xs i)) xs (+ i 1))))

(define (rf-walk S e)
  (cond ((rf-sym? e) (rf-ref S e #f))
        ((not (rf-list? e)) S)
        ((rf-form? e) (rf-walk-form S e))
        (else (rf-walk-from S e 1))))

(define (rf-walk-form S e)
  (let ((s (get e 1)))
    (cond ((and (not (rf-bound? S s)) (rf-multi-form? e))
           (let ((S1 (rf-ev S (list "multi"))))
             (let ((r (rf-special S1 e))) (if (= r nil) (rf-walk-from S1 e 2) r))))
          ((rf-bound? S s) (rf-walk-from S e 1))
          (else
           (let ((r (rf-special S e))) (if (= r nil) (rf-walk-from S e 1) r))))))

; The forms from index k: each walked, with its first function's index (the functions before it) in tops.
(define (rf-forms S forms k)
  (if (> k (len forms))
      S
      (rf-forms (assoc (rf-walk S (get forms k)) "tops" (conj (get S "tops") (get S "nl"))) forms (+ k 1))))

; ---- the top level: functions and literals ----

; A top-level function: [name, parameters list, first parameter index, body list, first body index], or nil.
(define (rf-defn f)
  (cond ((and (rf-define? f) (>= (len f) 2) (rf-list? (get f 2)))
         (let ((sig (get f 2)))
           (if (and (>= (len sig) 1) (rf-sym? (get sig 1)))
               (list (get sig 1) sig 2 f 3)
               nil)))
        ((and (rf-define? f) (= (len f) 3) (rf-sym? (get f 2)) (rf-fn? (get f 3)))
         (list (get f 2) (get (get f 3) 2) 1 (get f 3) 3))
        (else nil)))

; A literal definition: (define name literal).
(define (rf-literal-def? f)
  (and (rf-define? f) (= (len f) 3) (rf-sym? (get f 2)) (rf-literal? (get f 3))))

; The definitions' counts (by "def" events) and the assigned globals ("unb"), from the events evs.
(define (rf-inc t k) (assoc t k (if (= (get t k) nil) 1 (+ (get t k) 1))))
(define (rf-tally evs defs unb)
  (if (= evs nil)
      (list defs unb)
      (let ((ev (get evs 1)))
        (cond ((= (get ev 1) "def") (rf-tally (get evs 2) (rf-inc defs (get ev 2)) unb))
              ((= (get ev 1) "unb") (rf-tally (get evs 2) defs (assoc unb (get ev 2) #t)))
              (else (rf-tally (get evs 2) defs unb))))))

; Whether a global is fixed: defined once, and never assigned.
(define (rf-fixed? defs unb name) (and (= (get defs name) 1) (= (get unb name) nil)))

; The fixed top-level functions: [name, function index, arity], in order, as a list.
(define (rf-functions forms tops defs unb k acc)
  (if (> k (len forms))
      acc
      (let ((d (rf-defn (get forms k))))
        (rf-functions forms tops defs unb (+ k 1)
          (if (and (= (kind d) "table") (rf-fixed? defs unb (get d 1)) (= (rf-params-end (get d 2) (get d 3)) (len (get d 2))))
              (conj acc (list (get d 1) (get tops k) (+ (- (len (get d 2)) (get d 3)) 1)))
              acc)))))

; The fixed top-level literals: [name, form index], in order.
(define (rf-literals forms defs unb k acc)
  (if (> k (len forms))
      acc
      (let ((f (get forms k)))
        (rf-literals forms defs unb (+ k 1)
          (if (and (rf-literal-def? f) (rf-fixed? defs unb (get f 2))) (conj acc (list (get f 2) k)) acc)))))

; ---- single-valued functions ----

; The walk of `one`, which is true when an expression returns exactly one value on every path: X holds
; the operators ("ops"), the primitives ("prims") and the single-valued names ("single").
(define (rf-one X e)
  (cond ((not (rf-list? e)) #t)
        ((not (rf-form? e)) #f)
        ((= (get e 1) "quote") #t)
        ((= (get e 1) "return") (and (= (len e) 2) (rf-all-one X e 2)))
        (else
         (let ((r (rf-binding X e)))
           (if (= (kind r) "nil")
               (and (or (get RF-QUIET (get e 1)) (get (get X "ops") (get e 1)) (get (get X "prims") (get e 1)) (get (get X "single") (get e 1)))
                    (rf-all-one X e 2))
               r)))))

(define (rf-all-one X xs i)
  (if (> i (len xs)) #t (and (rf-one X (get xs i)) (rf-all-one X xs (+ i 1)))))

; Each item of xs from index i is a list whose items from index j all return one value.
(define (rf-all-lists X xs i j)
  (if (> i (len xs))
      #t
      (and (rf-list? (get xs i)) (rf-all-one X (get xs i) j) (rf-all-lists X xs (+ i 1) j))))

; A binding form's verdict (nil when e is no binding form), read by its structure.
(define (rf-binding X e)
  (let ((h (get e 1)) (first (get e 2)) (n (len e)))
    (cond ((< n 2) nil)
          ((and (= h "let") (rf-list? first)) (and (rf-all-lists X first 1 2) (rf-all-one X e 3)))
          ((= h "cond") (rf-all-lists X e 2 1))
          ((or (= h "fn") (= h "for") (= h "forin"))
           (and (rf-all-one X e 3) (or (not (rf-list? first)) (rf-all-one X first 2))))
          ((and (or (= h "define") (= h "defnative")) (rf-list? first)) (rf-all-one X e 3))
          ((and (= h "let-values") (rf-list? first))
           (and (or (= (kind (get first 2)) "nil") (rf-one X (get first 2))) (rf-all-one X e 3)))
          ((and (= h "set-values!") (= n 3)) (rf-one X (get e 3)))
          (else nil))))

; The names of the definitions (defns: [name, ...] tables), as a set and its size.
(define (rf-names defns k set n)
  (if (> k (len defns))
      (list set n)
      (let ((name (get (get defns k) 1)))
        (if (get set name)
            (rf-names defns (+ k 1) set n)
            (rf-names defns (+ k 1) (assoc set name #t) (+ n 1))))))

; One pass: the names of set that stay single-valued under set (the single set in X).
(define (rf-pass X defns k set n)
  (if (> k (len defns))
      (list set n)
      (let ((d (get defns k)))
        (if (and (get (get X "single") (get d 1)) (not (get set (get d 1))) (rf-all-one X (get d 4) (get d 5)))
            (rf-pass X defns (+ k 1) (assoc set (get d 1) #t) (+ n 1))
            (rf-pass X defns (+ k 1) set n)))))

; The greatest set of single-valued names: passes until one removes nothing.
(define (rf-fix X defns set n)
  (let ((next (rf-pass (assoc X "single" set) defns 1 (table) 0)))
    (if (= (get next 2) n) set (rf-fix X defns (get next 1) (get next 2)))))

; The definitions of the forms, [name, parameters, ...] as rf-defn makes them, in order.
(define (rf-defns forms k acc)
  (if (> k (len forms))
      acc
      (let ((d (rf-defn (get forms k))))
        (rf-defns forms (+ k 1) (if (= (kind d) "table") (conj acc d) acc)))))

; The single-valued names among the definitions, as a set (the names map to true).
(define (rf-singles X defns)
  (let ((init (rf-names defns 1 (table) 0)))
    (rf-fix X defns (get init 1) (get init 2))))

; The names of the definitions that are in set, in order (a name a second definition repeats is listed twice).
(define (rf-single-names defns set k acc)
  (if (> k (len defns))
      acc
      (let ((name (get (get defns k) 1)))
        (rf-single-names defns set (+ k 1) (if (get set name) (conj acc name) acc)))))

; ---- the entry ----

(define (rust-facts forms prims ops)
  (let ((S (rf-forms (rf-state) forms 1)))
    (let ((tallied (rf-tally (get S "ev") (table) (table))))
      (let ((defs (get tallied 1)) (unb (get tallied 2)) (defns (rf-defns forms 1 (table))) (tops (get S "tops")))
        (let ((X (assoc (assoc (table) "ops" (rf-set ops)) "prims" (rf-set prims))))
          (list (get S "ev")
                (rf-functions forms tops defs unb 1 (table))
                (rf-literals forms defs unb 1 (table))
                (rf-single-names defns (rf-singles X defns) 1 (table))))))))
