; Annex B.3.3: a sloppy function declared in a block, a switch case or an if branch also binds a var of its
; name in the var scope (a function body, a script, an eval). Static: the var names are collected when a body
; is compiled (annexb-names), and the copy from the block's binding to the var is a statement at the
; declaration's place (AnnexCopy, from hoist-block). A block's function binds as (name . blockfn).
; The var scope starts at a marker entry (var-mark) in sc: the entries before it are the blocks around the
; statement, the entries after it the var scope's own names and the scopes outside.

; ---- the names: outer is the lexical names of the enclosing blocks (a conflict with a var of the same name)
(define (annexb-body body) (annexb-names body (pair-names (lexical-decls body))))
(define (annexb-names ss outer)
  (if (%null? ss) (quote ()) (app (annexb-stmt (%car ss) outer) (annexb-names (%cdr ss) outer))))
(define (annexb-stmt s outer)
  (if (%null? s) (quote ())
      (let ((t (tag s)))
        (cond ((%eq? t (quote Block)) (annexb-block (kid s 1) outer))
              ((%eq? t (quote If)) (app (annexb-branch (kid s 2) outer) (annexb-branch (kid-or s 3) outer)))
              ((%eq? t (quote Try)) (app (annexb-block (kid s 1) outer) (app (annexb-block (kid s 3) (app (catch-conflicts (kid s 2)) outer)) (annexb-block (kid s 4) outer))))
              ((%eq? t (quote Switch)) (annexb-block (cases-stmts (kid s 2)) outer))
              ((%eq? t (quote While)) (annexb-stmt (kid s 2) outer))
              ((%eq? t (quote DoWhile)) (annexb-stmt (kid s 1) outer))
              ((%eq? t (quote For)) (annexb-stmt (kid s 4) (app (head-names (kid s 1)) outer)))
              ((%eq? t (quote ForIn)) (annexb-stmt (kid s 3) (app (head-names (kid s 1)) outer)))
              ((%eq? t (quote ForOf)) (annexb-stmt (kid s 3) (app (head-names (kid s 1)) outer)))
              ((if (%eq? t (quote Labeled)) #t (%eq? t (quote With))) (annexb-stmt (kid s 2) outer))
              (else (quote ()))))))
; a catch parameter that is a pattern is lexical for its block (a simple one may be redeclared by var, B.3.5)
(define (catch-conflicts p) (if (%null? p) (quote ()) (if (str-node? p) (quote ()) (pat-names p))))
; the names a for statement's head declares with let or const (they enclose its body)
(define (head-names h) (if (%null? h) (quote ()) (map sc-name (lexical-decls (list1 h)))))
(define (annexb-branch b outer)
  (cond ((%null? b) (quote ())) ((is-fn b) (annexb-block (list1 b) outer)) (else (annexb-stmt b outer))))
; a block's own candidates, then the candidates of the statements in it, which see its names as outer
(define (annexb-block ss outer)
  (app (annexb-fns ss outer (map sc-name (lexical-decls ss))) (annexb-names ss (app (map sc-name (lexical-decls ss)) outer))))
(define (annexb-fns ss outer group)
  (keep (fn (n) (if (mem? n outer) #f (%eq? (count-eq n group) 1))) (plain-fn-names ss)))
(define (plain-fn-names ss) (map (fn (s) (name-of (kid s 1))) (keep plain-fn? ss)))
(define (plain-fn? s) (if (is-fn s) (if (flag? (kid s 4)) #f (not (flag? (kid s 5)))) #f))
(define (count-eq x xs) (if (%null? xs) 0 (%add (if (%eq? x (%car xs)) 1 0) (count-eq x (%cdr xs)))))
(define (pair-names ds) (map sc-name (keep pair? ds)))

; ---- the var scope in sc
(define (var-mark) (%cons (quote %varscope) (quote meta)))
; an eval's marker: its var names go to the call site, where a parameter of that name is the var too
(define (eval-mark) (%cons (quote %evalscope) (quote meta)))
(define (var-mark? x) (if (%eq? (sc-name x) (quote %varscope)) #t (%eq? (sc-name x) (quote %evalscope))))
; the scope from the var scope's marker outward: where a block's copy writes
(define (var-tail sc) (if (%null? sc) (quote ()) (if (var-mark? (%car sc)) sc (var-tail (%cdr sc)))))
; the slots between sc's head and the var scope
(define (var-depth sc i)
  (cond ((%null? sc) i) ((var-mark? (%car sc)) i) ((meta? (%car sc)) (var-depth (%cdr sc) i)) (else (var-depth (%cdr sc) (%add i 1)))))
; a binding that a block's function binds: a function of a block, or a let, const or class
(define (block-binding? k) (if (%eq? k (quote catch)) #f (if (%eq? k (quote blockfn)) #t (tdz-kind? k))))
(define (block-binds ns) (map (fn (d) (if (pair? d) d (%cons d (quote blockfn)))) ns))
; an enclosing block of the statement binds n (so a var n would be an early error)
(define (before-conflict? n sc)
  (cond ((%null? sc) #f) ((var-mark? (%car sc)) #f)
        ((if (%eq? (sc-name (%car sc)) n) (block-binding? (sc-kind (%car sc))) #f) #t)
        (else (before-conflict? n (%cdr sc)))))
; the var scope's own binding of n, as seen from the var scope's marker, is a var (or none: a script); a
; parameter is one too in an eval (ev)
(define (var-first? n sc ev)
  (cond ((%null? sc) #t) ((meta? (%car sc)) (var-first? n (%cdr sc) ev))
        ((%eq? (sc-name (%car sc)) n)
         (cond ((%eq? (sc-kind (%car sc)) (quote var)) #t) ((%eq? (sc-kind (%car sc)) (quote param)) ev) (else #f)))
        (else (var-first? n (%cdr sc) ev))))
(define (eval-scope? sc) (let ((t (var-tail sc))) (if (%null? t) #f (%eq? (sc-name (%car t)) (quote %evalscope)))))
(define (annex-ok? n group sc)
  (if (strict? sc) #f
      (if (before-conflict? n sc) #f
          (if (%lt 1 (count-eq n (map sc-name (lexical-decls group)))) #f (var-first? n (var-tail sc) (eval-scope? sc))))))

; ---- a block's statements: the function declarations first (their initialization), then each one's place
; holds an AnnexCopy: the block's binding copied to the var when the declaration is reached
(define (hoist-block ss group sc)
  (app (keep is-fn ss) (map (fn (s) (if (is-fn s) (annex-copy-of s group sc) s)) ss)))
(define (annex-copy-of s group sc)
  (let ((n (name-of (kid s 1))))
    (%cons (quote AnnexCopy) (list1 (if (plain-fn? s) (if (annex-ok? n group sc) n (quote ())) (quote ()))))))
(define (cx-annex-copy n sc)
  (if (%null? n) (fn (env) NORMAL)
      (let* ((rd (cx-var n sc)) (wr (env-skip-set (cx-set n (var-tail sc)) (var-depth sc 0))))
        (fn (env) (begin (wr env (rd env)) NORMAL)))))

; ---- eval: the names a sloppy eval declares in its call site's scope (B.3.3.3): not those it cannot
(define (eval-annex ss sc lex vars)
  (keep (fn (n) (if (mem? n vars) #f (annex-declarable? n sc))) (annexb-names ss (pair-names lex))))
(define (annex-declarable? n sc)
  (let ((h (var-home n sc 0)))
    (cond ((%eq? h (quote lex)) #f)
          ((%eq? h (quote global)) (if (mem? n (%load GLOBAL-LEX 0)) #f (if (js-has G n) #t (is-extensible G))))
          (else #t))))
