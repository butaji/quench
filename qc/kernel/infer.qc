; infer.qc: type and effect inference for KQ terms, an abstract interpreter over the kernel's forms.
;
; A KQ term is QC data: a list (a form or an application), a string (a symbol), a number, or #f
; (the symbol #f). Its value is abstracted by a fact, a table whose "k" is the kind: bot (no value),
; int, float, sym, list, ptr, fn or top (any value). An int's range is "lo" and "hi" (absent: -inf
; and +inf); a sym's exact name is "v" when known; a fn's signature is "p" (its parameter facts), "r"
; (its result fact) and "e" (its latent effects).
;
; EFFECTS is a bit set: E-STATE (%store, %alloc), E-CTL (shift), E-IO (%write, %exit).
; LIFETIMES: each allocation site (%alloc, %cons, fn) has a level, local, returned, captured or stored
; (see the escape section), printed after " | " in program order.
; Evaluating a term returns (list FACT EFFECTS CALLS). CALLS lists (name args) for each call of a
; variable: the let that binds name joins them into that function's parameters (monovariant).
;
; A let is a fixpoint. A pass evaluates its bindings and body under the current facts of the names,
; joins each new fact into the old one, and repeats until nothing changes. A fn that escapes (is used
; as a value) takes top parameters. A name whose fact changes a third time has its ranges widened to
; infinite, so the iteration terminates.

(define E-STATE 1)
(define E-CTL 2)
(define E-IO 4)
(define E-ALL 7)
(define E-NOT-CTL 5)
(define EFF-NAMES (list (list "Ctl" E-CTL) (list "IO" E-IO) (list "State" E-STATE)))
(define INF-WIDEN-AFTER 3)
(define INF-NO-CALLS (list))

; ---- facts ----

(define INF-BOT (assoc (table) "k" "bot"))
(define INF-TOP (assoc (table) "k" "top"))
(define (inf-kind k) (assoc (table) "k" k))
(define (inf-int lo hi) (assoc (assoc (assoc (table) "k" "int") "lo" lo) "hi" hi))
(define INF-INT (inf-int nil nil))
(define (inf-sym v) (assoc (assoc (table) "k" "sym") "v" v))
(define (inf-fn ps r e) (assoc (assoc (assoc (assoc (table) "k" "fn") "p" ps) "r" r) "e" e))
(define (inf-is? f k) (= (get f "k") k))
(define (inf-lo f) (if (inf-is? f "int") (get f "lo") nil))
(define (inf-hi f) (if (inf-is? f "int") (get f "hi") nil))
(define (inf-fin? x) (not (= x nil)))

(define (inf-repeat f n i acc) (if (> i n) acc (inf-repeat f n (+ i 1) (conj acc f))))

(define (inf-join a b) (inf-with-sites (inf-join-kind a b) (inf-site-union (inf-sites a) (inf-sites b))))

(define (inf-join-kind a b)
  (cond ((inf-is? a "bot") b)
        ((inf-is? b "bot") a)
        ((or (inf-is? a "top") (inf-is? b "top")) INF-TOP)
        ((not (= (get a "k") (get b "k"))) INF-TOP)
        ((inf-is? a "int") (inf-int (inf-low (inf-lo a) (inf-lo b)) (inf-high (inf-hi a) (inf-hi b))))
        ((inf-is? a "sym") (if (= (get a "v") (get b "v")) a (inf-kind "sym")))
        ((inf-is? a "fn")
         (if (= (len (get a "p")) (len (get b "p")))
             (inf-fn (inf-join-lists (get a "p") (get b "p") 1 (list)) (inf-join (get a "r") (get b "r")) (| (get a "e") (get b "e")))
             INF-TOP))
        (else a)))

; The join of two int bounds: nil (infinite) absorbs.
(define (inf-low x y) (if (or (= x nil) (= y nil)) nil (if (< x y) x y)))
(define (inf-high x y) (if (or (= x nil) (= y nil)) nil (if (> x y) x y)))

(define (inf-join-lists xs ys i acc)
  (if (> i (len xs)) acc (inf-join-lists xs ys (+ i 1) (conj acc (inf-join (get xs i) (get ys i))))))

; Sites only grow in a join, so equal counts are equal sets.
(define (inf-eq a b) (and (= (len (inf-sites a)) (len (inf-sites b))) (inf-eq-kind a b)))

(define (inf-eq-kind a b)
  (cond ((not (= (get a "k") (get b "k"))) #f)
        ((inf-is? a "fn") (and (= (get a "e") (get b "e")) (inf-eq (get a "r") (get b "r")) (inf-eq-lists (get a "p") (get b "p") 1)))
        (else (and (= (get a "lo") (get b "lo")) (= (get a "hi") (get b "hi")) (= (get a "v") (get b "v"))))))

(define (inf-eq-lists xs ys i)
  (cond ((not (= (len xs) (len ys))) #f)
        ((> i (len xs)) #t)
        (else (and (inf-eq (get xs i) (get ys i)) (inf-eq-lists xs ys (+ i 1))))))

(define (inf-widen-fact f)
  (cond ((inf-is? f "int") INF-INT)
        ((inf-is? f "fn") (inf-with-sites (inf-fn (inf-widen-lists (get f "p") 1 (list)) (inf-widen-fact (get f "r")) (get f "e")) (inf-sites f)))
        (else f)))

(define (inf-widen-lists xs i acc)
  (if (> i (len xs)) acc (inf-widen-lists xs (+ i 1) (conj acc (inf-widen-fact (get xs i))))))

; Whether a test can be false (int 0 or the symbol #f) and can be true.
(define (inf-may-true f)
  (cond ((inf-is? f "int") (not (and (= (inf-lo f) 0) (= (inf-hi f) 0))))
        ((inf-is? f "sym") (if (= (get f "v") nil) #t (not (= (get f "v") "#f"))))
        ((inf-is? f "bot") #f)
        (else #t)))

(define (inf-may-false f)
  (cond ((inf-is? f "int") (and (or (= (inf-lo f) nil) (<= (inf-lo f) 0)) (or (= (inf-hi f) nil) (>= (inf-hi f) 0))))
        ((inf-is? f "sym") (if (= (get f "v") nil) #t (= (get f "v") "#f")))
        ((inf-is? f "top") #t)
        (else #f)))

; ---- escape: where an allocation's value goes ----
; A value's fact carries its sites (the terms %alloc, %cons and fn that made it) in "s". A flow out of
; its frame or into the heap is an event (site (level)) in the CALLS list. A site's lifetime is the
; highest level of its events, LOCAL when it has none. RETURNED: out of a frame. CAPTURED: into a
; closure or a continuation. STORED: into the heap, or to an unknown callee or top parameter.
(define ESC-LOCAL 1)
(define ESC-RETURNED 2)
(define ESC-CAPTURED 3)
(define ESC-STORED 4)
(define ESC-NAMES (list "local" "returned" "captured" "stored"))
(define INF-STORE-ARGS (assoc (assoc (table) "%store" (list 3)) "%cons" (list 1 2)))

(define (inf-sites f) (if (= (get f "s") nil) (list) (get f "s")))
(define (inf-with-sites f s) (assoc f "s" s))
(define (inf-site-union a b) (inf-site-add b 1 a))
(define (inf-site-add b i acc)
  (if (> i (len b)) acc (inf-site-add b (+ i 1) (if (inf-in? (get b i) acc) acc (conj acc (get b i))))))
(define (inf-stores name) (if (= (get INF-STORE-ARGS name) nil) (list) (get INF-STORE-ARGS name)))

(define (inf-mark sites level) (inf-mark-from sites level 1 (list)))
(define (inf-mark-from sites level i acc)
  (if (> i (len sites)) acc (inf-mark-from sites level (+ i 1) (conj acc (list (get sites i) (list level))))))
; The events of the sites of the facts at the indices idxs (those in range).
(define (inf-mark-facts facts idxs level i acc)
  (cond ((> i (len idxs)) acc)
        ((> (get idxs i) (len facts)) (inf-mark-facts facts idxs level (+ i 1) acc))
        (else (inf-mark-facts facts idxs level (+ i 1) (inf-cat acc (inf-mark (inf-sites (get facts (get idxs i))) level))))))
(define (inf-mark-all facts level i acc)
  (if (> i (len facts)) acc (inf-mark-all facts level (+ i 1) (inf-cat acc (inf-mark (inf-sites (get facts i)) level)))))

; The arguments passed to a top parameter (an escaped fn's, or an unknown callee's) are stored.
(define (inf-escaping-args ps facts i acc)
  (cond ((> i (len facts)) acc)
        ((inf-is? (get ps i) "top") (inf-escaping-args ps facts (+ i 1) (inf-cat acc (inf-mark (inf-sites (get facts i)) ESC-STORED))))
        (else (inf-escaping-args ps facts (+ i 1) acc))))

; Every term under t, quoted data excluded, in order.
(define (inf-walk t acc)
  (if (and (= (kind t) "table") (not (= (get t 1) "quote"))) (inf-walk-kids t 1 (conj acc t)) acc))
(define (inf-walk-kids t i acc) (if (> i (len t)) acc (inf-walk-kids t (+ i 1) (inf-walk (get t i) acc))))
(define (inf-site? t) (and (= (kind t) "table") (or (= (get t 1) "%alloc") (= (get t 1) "%cons") (= (get t 1) "fn"))))
(define (inf-site-terms ts i acc)
  (cond ((> i (len ts)) acc)
        ((inf-site? (get ts i)) (inf-site-terms ts (+ i 1) (conj acc (get ts i))))
        (else (inf-site-terms ts (+ i 1) acc))))

; The names a term uses (its strings, quoted data excluded).
(define (inf-used t acc)
  (cond ((= (kind t) "string") (conj acc t))
        ((and (= (kind t) "table") (not (= (get t 1) "quote"))) (inf-used-kids t 1 acc))
        (else acc)))
(define (inf-used-kids t i acc) (if (> i (len t)) acc (inf-used-kids t (+ i 1) (inf-used (get t i) acc))))

; The sites of the facts of the names body uses: what a closure over body captures.
(define (inf-env-sites env body) (inf-names-sites env (inf-used body (list)) 1 (list)))
(define (inf-names-sites env names i acc)
  (if (> i (len names)) acc (inf-names-sites env names (+ i 1) (inf-site-union acc (inf-sites (inf-var (get names i) env))))))

; A closure: its fact is its own site and the sites it captures. Its body's value leaves the frame.
(define (inf-closure site ps r env body)
  (let ((caps (inf-env-sites env body)))
    (inf-res (inf-with-sites (inf-fn ps (inf-ty r) (inf-eff r)) (inf-site-union (list site) caps))
             0
             (inf-cat (inf-cat (inf-calls r) (inf-mark (inf-sites (inf-ty r)) ESC-RETURNED)) (inf-mark caps ESC-CAPTURED)))))

; ---- int ranges, as the transfer functions of the ops ----

(define (inf-plus a b) (if (or (= a nil) (= b nil)) nil (+ a b)))
(define (inf-minus a b) (if (or (= a nil) (= b nil)) nil (- a b)))
(define (inf-neg a) (if (= a nil) nil (- 0 a)))
(define (inf-min4 a b c d) (inf-low (inf-low a b) (inf-low c d)))
(define (inf-max4 a b c d) (inf-high (inf-high a b) (inf-high c d)))

(define (inf-rng-full args) INF-INT)
(define (inf-rng-zero args) (inf-int 0 0))
(define (inf-rng-bool args) (inf-int 0 1))
(define (inf-rng-nonneg args) (inf-int 0 nil))

(define (inf-rng-add args)
  (let ((a (get args 1)) (b (get args 2)))
    (inf-int (inf-plus (inf-lo a) (inf-lo b)) (inf-plus (inf-hi a) (inf-hi b)))))

(define (inf-rng-sub args)
  (let ((a (get args 1)) (b (get args 2)))
    (inf-int (inf-minus (inf-lo a) (inf-hi b)) (inf-minus (inf-hi a) (inf-lo b)))))

(define (inf-rng-neg args)
  (let ((a (get args 1)))
    (inf-int (inf-neg (inf-hi a)) (inf-neg (inf-lo a)))))

(define (inf-rng-mul args)
  (let ((a (get args 1)) (b (get args 2)))
    (if (or (= (inf-lo a) nil) (= (inf-hi a) nil) (= (inf-lo b) nil) (= (inf-hi b) nil))
        INF-INT
        (let ((p (* (inf-lo a) (inf-lo b))) (q (* (inf-lo a) (inf-hi b))) (r (* (inf-hi a) (inf-lo b))) (s (* (inf-hi a) (inf-hi b))))
          (inf-int (inf-min4 p q r s) (inf-max4 p q r s))))))

(define (inf-rng-lt args)
  (let ((a (get args 1)) (b (get args 2)))
    (cond ((and (inf-fin? (inf-hi a)) (inf-fin? (inf-lo b)) (< (inf-hi a) (inf-lo b))) (inf-int 1 1))
          ((and (inf-fin? (inf-lo a)) (inf-fin? (inf-hi b)) (>= (inf-lo a) (inf-hi b))) (inf-int 0 0))
          (else (inf-int 0 1)))))

(define (inf-rng-le args)
  (let ((a (get args 1)) (b (get args 2)))
    (cond ((and (inf-fin? (inf-hi a)) (inf-fin? (inf-lo b)) (<= (inf-hi a) (inf-lo b))) (inf-int 1 1))
          ((and (inf-fin? (inf-lo a)) (inf-fin? (inf-hi b)) (> (inf-lo a) (inf-hi b))) (inf-int 0 0))
          (else (inf-int 0 1)))))

(define (inf-rng-eq args)
  (let ((a (get args 1)) (b (get args 2)))
    (cond ((and (inf-fin? (inf-lo a)) (= (inf-lo a) (inf-hi a)) (inf-fin? (inf-lo b)) (= (inf-lo b) (inf-hi b)) (= (inf-lo a) (inf-lo b)))
           (inf-int 1 1))
          ((or (and (inf-fin? (inf-hi a)) (inf-fin? (inf-lo b)) (< (inf-hi a) (inf-lo b)))
               (and (inf-fin? (inf-hi b)) (inf-fin? (inf-lo a)) (< (inf-hi b) (inf-lo a))))
           (inf-int 0 0))
          (else (inf-int 0 1)))))

; ---- the ops: one table, (name arg-kinds result effect range). A result is a kind name, "int" for
; an int range from the range function, or a number: the argument whose value it returns.

(define (inf-op-row name kinds res eff rng) (list name kinds res eff rng))

(define (inf-op-add rows i acc)
  (if (> i (len rows)) acc (inf-op-add rows (+ i 1) (assoc acc (get (get rows i) 1) (get rows i)))))

(define INF-OPS
  (inf-op-add
   (list (inf-op-row "%add" (list "int" "int") "int" 0 inf-rng-add)
         (inf-op-row "%sub" (list "int" "int") "int" 0 inf-rng-sub)
         (inf-op-row "%mul" (list "int" "int") "int" 0 inf-rng-mul)
         (inf-op-row "%div" (list "int" "int") "int" 0 inf-rng-full)
         (inf-op-row "%rem" (list "int" "int") "int" 0 inf-rng-full)
         (inf-op-row "%and" (list "int" "int") "int" 0 inf-rng-full)
         (inf-op-row "%or" (list "int" "int") "int" 0 inf-rng-full)
         (inf-op-row "%xor" (list "int" "int") "int" 0 inf-rng-full)
         (inf-op-row "%shl" (list "int" "int") "int" 0 inf-rng-full)
         (inf-op-row "%shr" (list "int" "int") "int" 0 inf-rng-full)
         (inf-op-row "%neg" (list "int") "int" 0 inf-rng-neg)
         (inf-op-row "%lt" (list "int" "int") "int" 0 inf-rng-lt)
         (inf-op-row "%le" (list "int" "int") "int" 0 inf-rng-le)
         (inf-op-row "%eq" (list "int" "int") "int" 0 inf-rng-eq)
         (inf-op-row "%fadd" (list "float" "float") "float" 0 inf-rng-full)
         (inf-op-row "%fsub" (list "float" "float") "float" 0 inf-rng-full)
         (inf-op-row "%fmul" (list "float" "float") "float" 0 inf-rng-full)
         (inf-op-row "%fdiv" (list "float" "float") "float" 0 inf-rng-full)
         (inf-op-row "%flt" (list "float" "float") "int" 0 inf-rng-bool)
         (inf-op-row "%feq" (list "float" "float") "int" 0 inf-rng-bool)
         (inf-op-row "%i2f" (list "int") "float" 0 inf-rng-full)
         (inf-op-row "%f2i" (list "float") "int" 0 inf-rng-full)
         (inf-op-row "%alloc" (list "int") "ptr" E-STATE inf-rng-full)
         (inf-op-row "%load" (list "ptr" "int") "top" 0 inf-rng-full)
         (inf-op-row "%store" (list "ptr" "int" "any") 3 E-STATE inf-rng-full)
         (inf-op-row "%len" (list "ptr") "int" 0 inf-rng-nonneg)
         (inf-op-row "%eq?" (list "any" "any") "int" 0 inf-rng-bool)
         (inf-op-row "%kind" (list "any") "sym" 0 inf-rng-full)
         (inf-op-row "%car" (list "list") "top" 0 inf-rng-full)
         (inf-op-row "%cdr" (list "list") "top" 0 inf-rng-full)
         (inf-op-row "%cons" (list "any" "list") "list" 0 inf-rng-full)
         (inf-op-row "%null?" (list "list") "int" 0 inf-rng-bool)
         (inf-op-row "%write" (list "int" "any") "int" E-IO inf-rng-zero)
         (inf-op-row "%exit" (list "int") "bot" E-IO inf-rng-full))
   1 (table)))

; ---- evaluation ----

(define (inf-res t e c) (list t e c))
(define (inf-ty r) (get r 1))
(define (inf-eff r) (get r 2))
(define (inf-calls r) (get r 3))

(define (inf-cat a b) (inf-cat-from a b 1))
(define (inf-cat-from a b i) (if (> i (len b)) a (inf-cat-from (conj a (get b i)) b (+ i 1))))

(define (inf-var s env)
  (if (= s "#f") (inf-sym "#f") (let ((f (get env s))) (if (= f nil) INF-TOP f))))

(define (inf-ev t env)
  (cond ((= (kind t) "int") (inf-res (inf-int t t) 0 INF-NO-CALLS))
        ((= (kind t) "float") (inf-res (inf-kind "float") 0 INF-NO-CALLS))
        ((= (kind t) "boolean") (inf-res (inf-sym "#f") 0 INF-NO-CALLS))
        ((= (kind t) "string") (inf-res (inf-var t env) 0 INF-NO-CALLS))
        ((= (kind t) "table") (inf-form t env))
        (else (inf-res INF-TOP E-ALL INF-NO-CALLS))))

(define (inf-form t env)
  (let ((h (get t 1)))
    (cond ((= h "quote") (inf-quote (get t 2)))
          ((= h "fn") (inf-lit t env))
          ((= h "let") (inf-let (get t 2) (get t 3) env))
          ((= h "if") (inf-if (get t 2) (get t 3) (get t 4) env))
          ((= h "reset") (inf-reset (get t 2) env))
          ((= h "shift") (inf-shift (get t 2) (get t 3) env))
          ((and (= (kind h) "string") (not (= (get INF-OPS h) nil))) (inf-op (get INF-OPS h) t env))
          (else (inf-apply t env)))))

(define (inf-quote d)
  (cond ((= (kind d) "int") (inf-res (inf-int d d) 0 INF-NO-CALLS))
        ((= (kind d) "float") (inf-res (inf-kind "float") 0 INF-NO-CALLS))
        ((= (kind d) "string") (inf-res (inf-sym d) 0 INF-NO-CALLS))
        ((= (kind d) "boolean") (inf-res (inf-sym "#f") 0 INF-NO-CALLS))
        ((= (kind d) "table") (inf-res (inf-kind "list") 0 INF-NO-CALLS))
        (else (inf-res INF-TOP E-ALL INF-NO-CALLS))))

; A closure written where it is used: its parameters are unknown.
(define (inf-lit t env)
  (let ((ps (inf-repeat INF-TOP (len (get t 2)) 1 (list))))
    (inf-closure t ps (inf-ev (get t 3) (inf-bind env (get t 2) ps 1)) env (get t 3))))

(define (inf-bind env names facts i)
  (if (> i (len names)) env (inf-bind (assoc env (get names i) (get facts i)) names facts (+ i 1))))

(define (inf-reset body env)
  (let ((r (inf-ev body env)))
    (inf-res (inf-ty r) (& (inf-eff r) E-NOT-CTL) (inf-calls r))))

; The continuation is unknown; the shift's value reaches the reset's, so its type is top. The
; continuation holds the frames up to its reset, so any site of the program may be in it: all are
; captured (the program's sites are the fact "%sites" of the root environment).
(define (inf-shift k body env)
  (let ((r (inf-ev body (assoc env k INF-TOP))))
    (inf-res INF-TOP (| (inf-eff r) E-CTL) (inf-cat (inf-calls r) (inf-mark (inf-sites (inf-var "%sites" env)) ESC-CAPTURED)))))

(define (inf-if c th el env)
  (let ((rc (inf-ev c env)))
    (let ((tc (inf-ty rc)) (ec (inf-eff rc)) (cc (inf-calls rc)))
      (cond ((inf-is? tc "bot") (inf-res INF-BOT ec cc))
            ((and (inf-may-true tc) (inf-may-false tc)) (inf-both th el env ec cc))
            ((inf-may-true tc) (inf-branch (inf-ev th env) ec cc))
            (else (inf-branch (inf-ev el env) ec cc))))))

(define (inf-branch r ec cc) (inf-res (inf-ty r) (| ec (inf-eff r)) (inf-cat cc (inf-calls r))))

(define (inf-both th el env ec cc)
  (let ((rt (inf-ev th env)) (re (inf-ev el env)))
    (inf-res (inf-join (inf-ty rt) (inf-ty re))
             (| ec (| (inf-eff rt) (inf-eff re)))
             (inf-cat (inf-cat cc (inf-calls rt)) (inf-calls re)))))

; The arguments t[i..] evaluated: (list facts effects calls).
(define (inf-args t env i facts eff calls)
  (if (> i (len t))
      (list facts eff calls)
      (let ((r (inf-ev (get t i) env)))
        (inf-args t env (+ i 1) (conj facts (inf-ty r)) (| eff (inf-eff r)) (inf-cat calls (inf-calls r))))))

(define (inf-op row t env)
  (let ((a (inf-args t env 2 (list) 0 INF-NO-CALLS)))
    (let ((r (inf-op-value row (get a 1) (get a 2) (inf-cat (get a 3) (inf-mark-facts (get a 1) (inf-stores (get row 1)) ESC-STORED 1 (list))))))
      (if (or (= (get row 3) "ptr") (= (get row 3) "list"))
          (inf-res (inf-with-sites (inf-ty r) (list t)) (inf-eff r) (inf-calls r))
          r))))

(define (inf-op-value row facts eff calls)
  (let ((kinds (get row 2)) (res (get row 3)) (e (| eff (get row 4))))
    (cond ((not (= (len facts) (len kinds))) (inf-res INF-TOP E-ALL calls))
          ((inf-has-bot? facts 1) (inf-res INF-BOT e calls))
          ((not (inf-fits? kinds facts 1)) (inf-res INF-BOT e calls))
          ((= (kind res) "int") (inf-res (get facts res) e calls))
          ((= res "int") (inf-res ((get row 5) facts) e calls))
          (else (inf-res (inf-kind res) e calls)))))

(define (inf-has-bot? facts i)
  (cond ((> i (len facts)) #f)
        ((inf-is? (get facts i) "bot") #t)
        (else (inf-has-bot? facts (+ i 1)))))

(define (inf-fits? kinds facts i)
  (if (> i (len facts))
      #t
      (let ((want (get kinds i)) (have (get (get facts i) "k")))
        (and (or (= want "any") (= have "top") (= have want)) (inf-fits? kinds facts (+ i 1))))))

(define (inf-apply t env)
  (let ((h (get t 1)))
    (let ((rf (inf-ev h env)) (a (inf-args t env 2 (list) 0 INF-NO-CALLS)))
      (let ((calls (inf-cat (inf-cat (inf-calls rf) (get a 3))
                            (if (= (kind h) "string") (list (list h (get a 1))) INF-NO-CALLS))))
        (inf-call (inf-ty rf) (get a 1) (| (inf-eff rf) (get a 2)) calls)))))

(define (inf-call f facts eff calls)
  (cond ((inf-is? f "fn")
         (if (= (len (get f "p")) (len facts))
             (inf-res (get f "r") (| eff (get f "e")) (inf-cat calls (inf-escaping-args (get f "p") facts 1 (list))))
             (inf-res INF-TOP E-ALL (inf-cat calls (inf-mark-all facts ESC-STORED 1 (list))))))
        ((inf-is? f "bot") (inf-res INF-BOT eff calls))
        (else (inf-res INF-TOP E-ALL (inf-cat calls (inf-mark-all facts ESC-STORED 1 (list)))))))

; ---- let: the fixpoint over its names ----

(define (inf-in-from x xs i)
  (cond ((> i (len xs)) #f)
        ((= x (get xs i)) #t)
        (else (inf-in-from x xs (+ i 1)))))
(define (inf-in? x xs) (inf-in-from x xs 1))

(define (inf-expr binds i) (get (get binds i) 2))
(define (inf-fn-form? expr) (and (= (kind expr) "table") (= (get expr 1) "fn")))

(define (inf-names binds i acc)
  (if (> i (len binds)) acc (inf-names binds (+ i 1) (conj acc (get (get binds i) 1)))))

; The first facts of the names: a fn's parameters are top when it escapes, bot until called.
(define (inf-init binds names esc i E)
  (if (> i (len names))
      E
      (let ((x (get names i)) (expr (inf-expr binds i)))
        (inf-init binds names esc (+ i 1)
                  (assoc E x (if (inf-fn-form? expr)
                                 (inf-fn (inf-repeat (if (inf-in? x esc) INF-TOP INF-BOT) (len (get expr 2)) 1 (list)) INF-BOT 0)
                                 INF-BOT))))))

(define (inf-let binds body env)
  (let ((names (inf-names binds 1 (list))))
    (let ((E (inf-init binds names (inf-escapes names binds body) 1 (table))))
      (inf-fix binds body names env E (table)))))

(define (inf-fix binds body names env E N)
  (let ((p (inf-pass binds body names env E)))
    (if (inf-env-eq (get p 1) E names 1)
        (inf-res (get p 2) (get p 3) (inf-filter (get p 4) names 1 INF-NO-CALLS))
        (let ((w (inf-widen names 1 E (get p 1) N E N)))
          (inf-fix binds body names env (get w 1) (get w 2))))))

; One pass: (list new-environment body-fact effects calls).
(define (inf-pass binds body names env E)
  (let ((envp (inf-overlay env names E 1)))
    (let ((b (inf-bind-all binds names envp E 1 (list) 0 INF-NO-CALLS)))
      (let ((rb (inf-ev body envp)))
        (let ((calls (inf-cat (get b 3) (inf-calls rb))))
          (list (inf-new-env binds names (get b 1) E calls 1 E) (inf-ty rb) (| (get b 2) (inf-eff rb)) calls))))))

(define (inf-overlay env names E i)
  (if (> i (len names)) env (inf-overlay (assoc env (get names i) (get E (get names i))) names E (+ i 1))))

; The bindings' facts, effects and calls, from binding i on: (list values effects calls).
(define (inf-bind-all binds names envp E i vals eff calls)
  (if (> i (len binds))
      (list vals eff calls)
      (let ((expr (inf-expr binds i)))
        (if (inf-fn-form? expr)
            (let ((ps (get (get E (get names i)) "p")))
              (let ((c (inf-closure expr ps (inf-ev (get expr 3) (inf-bind envp (get expr 2) ps 1)) envp (get expr 3))))
                (inf-bind-all binds names envp E (+ i 1)
                              (conj vals (inf-ty c)) eff (inf-cat calls (inf-calls c)))))
            (let ((r (inf-ev expr envp)))
              (inf-bind-all binds names envp E (+ i 1)
                            (conj vals (inf-ty r)) (| eff (inf-eff r)) (inf-cat calls (inf-calls r))))))))

; Each name's fact joined with its pass's value; a fn's parameters are joined with its call sites.
(define (inf-new-env binds names vals E calls i acc)
  (if (> i (len names))
      acc
      (let ((x (get names i)) (v (get vals i)))
        (let ((v2 (if (inf-fn-form? (inf-expr binds i))
                      (inf-with-sites (inf-fn (inf-calls-join (get (get E x) "p") x calls 1) (get v "r") (get v "e")) (inf-sites v))
                      v)))
          (inf-new-env binds names vals E calls (+ i 1) (assoc acc x (inf-join (get E x) v2)))))))

(define (inf-calls-join ps x calls i)
  (if (> i (len calls))
      ps
      (let ((en (get calls i)))
        (inf-calls-join (if (and (= (get en 1) x) (= (len (get en 2)) (len ps))) (inf-join-lists ps (get en 2) 1 (list)) ps)
                        x calls (+ i 1)))))

(define (inf-env-eq A B names i)
  (cond ((> i (len names)) #t)
        ((inf-eq (get A (get names i)) (get B (get names i))) (inf-env-eq A B names (+ i 1)))
        (else #f)))

(define (inf-count counts x) (if (= (get counts x) nil) 0 (get counts x)))

; The changed names of new against old: the third change widens. Returns (list environment counts).
(define (inf-widen names i old new counts acc accN)
  (if (> i (len names))
      (list acc accN)
      (let ((x (get names i)))
        (if (inf-eq (get old x) (get new x))
            (inf-widen names (+ i 1) old new counts acc accN)
            (let ((c (+ (inf-count counts x) 1)))
              (inf-widen names (+ i 1) old new counts
                         (assoc acc x (if (>= c INF-WIDEN-AFTER) (inf-widen-fact (get new x)) (get new x)))
                         (assoc accN x c)))))))

; Calls that name none of this let's names pass on to the enclosing let.
(define (inf-filter calls names i acc)
  (if (> i (len calls))
      acc
      (let ((en (get calls i)))
        (inf-filter calls names (+ i 1) (if (inf-in? (get en 1) names) acc (conj acc en))))))

; The names a term uses other than in call position or as a binder (the fns that escape).
(define (inf-escapes names binds body) (inf-esc body names (inf-esc-binds binds names 1 (list))))

(define (inf-esc-binds binds names i acc)
  (if (> i (len binds)) acc (inf-esc-binds binds names (+ i 1) (inf-esc (inf-expr binds i) names acc))))

(define (inf-esc t names acc)
  (cond ((= (kind t) "string") (if (inf-in? t names) (conj acc t) acc))
        ((= (kind t) "table") (inf-esc-form t names acc))
        (else acc)))

(define (inf-esc-form t names acc)
  (let ((h (get t 1)))
    (cond ((= h "quote") acc)
          ((= h "fn") (inf-esc (get t 3) names acc))
          ((= h "shift") (inf-esc (get t 3) names acc))
          ((= h "let") (inf-esc (get t 3) names (inf-esc-binds (get t 2) names 1 acc)))
          (else (inf-esc-kids t names (if (= (kind h) "table") (inf-esc h names acc) acc) 2)))))

(define (inf-esc-kids t names acc i)
  (if (> i (len t)) acc (inf-esc-kids t names (inf-esc (get t i) names acc) (+ i 1))))

; ---- the program, and its printed form ----

; The program: its fact, effects, and events (its value leaves the program).
(define (infer t)
  (let ((r (inf-ev t (assoc (table) "%sites" (inf-with-sites INF-TOP (inf-site-terms (inf-walk t (list)) 1 (list)))))))
    (list (inf-ty r) (inf-eff r) (inf-cat (inf-calls r) (inf-mark (inf-sites (inf-ty r)) ESC-RETURNED)))))

; The lifetime of a site: the highest level of its events, LOCAL when none.
(define (inf-level-of site calls i lv)
  (if (> i (len calls))
      lv
      (let ((en (get calls i)))
        (inf-level-of site calls (+ i 1) (if (= (get en 1) site) (inf-max lv (get (get en 2) 1)) lv)))))
(define (inf-max a b) (if (> a b) a b))

; The lifetimes of the program's sites, in order, names separated by ", ".
(define (inf-level-names sites calls i acc)
  (if (> i (len sites))
      acc
      (let ((name (get ESC-NAMES (inf-level-of (get sites i) calls 1 ESC-LOCAL))))
        (inf-level-names sites calls (+ i 1) (if (= acc "") name (.. acc (.. ", " name)))))))
(define (inf-show-lifetimes t calls)
  (let ((sites (inf-site-terms (inf-walk t (list)) 1 (list))))
    (if (= (len sites) 0) "" (.. " | " (inf-level-names sites calls 1 "")))))

(define (inf-show-bound b default) (if (= b nil) default (tostring b)))

(define (inf-show-facts ps i)
  (if (> i (len ps))
      ""
      (.. (if (> i 1) ", " "") (.. (inf-show (get ps i)) (inf-show-facts ps (+ i 1))))))

(define (inf-show f)
  (let ((k (get f "k")))
    (cond ((= k "int") (.. "int [" (.. (inf-show-bound (get f "lo") "-inf") (.. ", " (.. (inf-show-bound (get f "hi") "+inf") "]")))))
          ((= k "sym") (if (= (get f "v") nil) "sym" (.. "sym(" (.. (get f "v") ")"))))
          ((= k "fn") (.. "fn(" (.. (inf-show-facts (get f "p") 1) (.. ") -> " (.. (inf-show (get f "r")) (.. " ! " (inf-show-eff (get f "e"))))))))
          (else k))))

(define (inf-eff-names e names i acc)
  (if (> i (len names))
      acc
      (let ((n (get names i)))
        (if (= (& e (get n 2)) 0)
            (inf-eff-names e names (+ i 1) acc)
            (inf-eff-names e names (+ i 1) (if (= acc "") (get n 1) (.. acc (.. ", " (get n 1)))))))))

(define (inf-show-eff e) (.. "{" (.. (inf-eff-names e EFF-NAMES 1 "") "}")))

; The printed (TYPE EFFECTS) of a term.
(define (infer-show t)
  (let ((r (infer t)))
    (.. (inf-show (get r 1)) (.. " " (.. (inf-show-eff (get r 2)) (inf-show-lifetimes t (get r 3)))))))

; The printed form of a file's program: its first form.
(define (infer-file forms) (infer-show (get forms 1)))
