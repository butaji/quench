(define (space-body made) (-> (Expr) (seq Stmt))
  (match made ((Call f _ _) (match f ((FuncExpr _ _ body _ _ _ _ _) body) (else (quote ())))) (else (quote ()))))
(define (space-path path n) (-> (sym sym) sym) (cat (list (whole-path path) "|" n)))
(define (whole-path path) (-> (sym) sym)
  (let ((i (byte-at path 59 (last-bar path 0 0)))) (if (< i 0) path (%slice path 0 i))))
(define (last-bar x i at) (-> (sym int int) int)
  (let ((c (%symbyte x i))) (if (< c 0) (if (< 0 at) at i) (last-bar x (+ i 1) (if (= c 124) i at)))))
(define (single-part? ds) (-> ((seq SVal)) truth) (if (pair? ds) (%null? (%cdr ds)) #t))
(define (spaces-put mods path src m body) (-> ((NameMap SMod) sym sym SMod (seq Stmt)) (NameMap SMod))
  (match m
    ((SMod _ _ _ _ vals _ changed _)
     (fold
       (fn (s mods)
         (match (stmt-at s)
           ((TsSpace n made)
            (let* ((home (space-path path n))
                   (ds (nm-get vals n (quote ())))
                   (all (concat-map (fn (d) (match d ((SVal _ x) (space-part x n)))) ds))
                   (in (space-body made))
                   (at (part-path home (stmt-pos s 0)))
                   (told
                     (concat-map
                       (fn (x)
                         (match (stmt-at x)
                           ((TsDecl kind k _ _) (case kind ((type interface) (list k)) (else (quote ()))))
                           (else (quote ()))))
                       (exported all)))
                   (make (fn (at in links) (SMod at src in (types-of in) (vals-of in) links changed (quote ())))))
              (if (single-part? ds)
                (spaces-put mods home src (make home in (links-of home in)) in)
                (nm-put (spaces-put mods home src (make home all (links-of home all)) all) at
                  (make at in (fold (fn (k t) (nm-put t k (SLink home k))) (links-of at in) told))))))
           (else mods)))
       (nm-put mods path m) body))))
(define (space-part s n) (-> (Stmt sym) (seq Stmt))
  (match (stmt-at s) ((TsSpace m made) (if (%eq? m n) (space-body made) (quote ()))) (else (quote ()))))
(define (part-path home pos) (-> (sym int) sym) (cat (list home ";" (%sys-show pos))))
(define (exported ss) (-> ((seq Stmt)) (seq Stmt))
  (concat-map
    (fn (s)
      (match s
        ((At _ x) (exported (list x)))
        ((ExportNamed d _ _) (if (%null? d) (quote ()) (list d)))
        (else (quote ()))))
    ss))
(define (values-of s) (-> (Stmt) (seq sym))
  (match (stmt-at s)
    ((VarDecl _ ds _) (names-declared ds))
    ((FuncDecl w _ _ _ _ _ _ _) (if (%null? w) (quote ()) (list (word-text w))))
    ((ClassDecl c) (match c ((Class w _ _ _ _ _) (if (%null? w) (quote ()) (list (word-text w)))) (else (quote ()))))
    ((TsDecl kind n _ _) (if (%eq? kind (quote enum)) (list n) (quote ())))
    ((TsSpace n _) (list n))
    (else (quote ()))))
(define (space-type env n) (-> (SEnv sym) ST)
  (let* ((g (env-g env)) (m (mod-in g (space-path (path-of env) n))))
    (match m
      ((SMod _ _ body _ _ _ _ _)
       (SObj
         (mems-of
           (map
             (fn (k)
               (let ((t (value-type g m k)))
                 (SMem k (if (%null? t) (st-refuse env (cat (list k " has no type"))) t) 0 1)))
             (concat-map values-of (exported body))))
         (quote ()))))))
(define (st-space env n made) (-> (SEnv sym Expr) Outcome)
  (let* ((parts-of (match (env-mod env) ((SMod _ _ _ _ vals _ _ _) (nm-get vals n (quote ())))))
         (body (space-body made))
         (home (space-path (path-of env) n))
         (names (match (mod-in (env-g env) home) ((SMod _ _ all _ _ _ _ _) (concat-map names-given all)))))
    (begin
      (each
        (fn (d)
          (match d
            ((SVal _ x)
             (match x
               ((TsSpace _ _) 0)
               (else
                 (st-refuse env (cat (list "another " n " is declared: only parts of one namespace are joined"))))))))
        parts-of)
      (if (single-part? parts-of)
        0
        (if (%eq (len (uniq names)) (len names))
          0
          (st-refuse env (cat (list "two parts of " n " declare the same name")))))
      (each
        (fn (s)
          (if (quiet-stmt? "" s)
            0
            (st-refuse (with-pos env (stmt-pos s 0))
              "a call in a namespace could read a member that is not set yet: put it in a function")))
        body)
      (flow-in env
        (st-block
          (in-mod (drop-paths env)
            (mod-in (env-g env) (if (single-part? parts-of) home (part-path home (env-pos env)))))
          body)))))
(define (quiet-stmt? n s) (-> (sym Stmt) truth)
  (match (stmt-at s)
    ((VarDecl _ ds _) (all? (fn (d) (match d ((Declarator _ v) (if (%null? v) #t (quiet-but? n v))))) ds))
    ((ClassDecl c)
     (if (%eq? n "")
       #t
       (match c
         ((Class _ _ _ ms _ _)
          (not
            (any?
              (fn (m)
                (match m
                  ((MemberDef kind _ v st _ _) (if (%eq st 0) #f (if (str-is? kind (quote field)) (not (%null? v)) #f)))
                  (else #f)))
              ms)))
         (else #f))))
    ((TsSpace _ made) (all? (fn (x) (quiet-stmt? n x)) (space-body made)))
    ((ExprStmt e _) (arm? Str e))
    ((Import _ _ _ _ _) #t)
    ((ExportFrom _ _) #t)
    ((ExportAll _ _) #t)
    ((FuncDecl _ _ _ _ _ _ _ _) #t)
    ((TsDecl _ _ _ _) #t)
    ((Empty) #t)
    (else #f)))
(define (early-names ss) (-> ((seq Stmt)) (seq sym))
  (match
    (fold
      (fn (s got)
        (match got
          ((SoFar past names)
           (let ((n
                   (match (stmt-at s)
                     ((TsDecl kind n _ _) (if (%eq? kind (quote enum)) n ""))
                     ((TsSpace n made) (if (pair? (concat-map values-of (space-body made))) n ""))
                     (else ""))))
             (SoFar (%cons s past)
               (if
                 (if (%eq? n "")
                   #t
                   (if (all? (fn (x) (quiet-stmt? n x)) past)
                     #t
                     (not (nm-has? (reached ss (keep (fn (x) (%null? (space-part x n))) past) (quote ())) n))))
                 names
                 (%cons n names)))))))
      (SoFar (quote ()) (quote ())) ss)
    ((SoFar _ names) names)))
(data SoFars (SoFar (past (seq Stmt)) (names (seq sym))))
(define (space-home env n) (-> (SEnv sym) sym)
  (match (env-mod env)
    ((SMod path _ _ _ _ links _ _)
     (let ((at (space-path path n)) (l (nm-get links n (quote ()))) (g (env-g env)))
       (cond
         ((nm-has? (gl-mods g) at) at)
         ((not (%null? l))
          (match l
            ((SLink from name)
             (match (given g from name (quote ()))
               ((SLink p k) (cond ((%eq? k "") "") ((%eq? k "*") p) (else (space-home (mod-env g (mod-in g p)) k))))))))
         ((inner-path? path) (space-home (mod-env g (mod-in g (outer-path path))) n))
         (else ""))))))
(define (type-within env n i args) (-> (SEnv sym int (seq ST)) ST)
  (let ((home (space-home env (%slice n 0 i))))
    (if (%eq? home "") (enum-one env n i) (type-in env home (%slice n 0 i) (%slice n (+ i 1) (%byte-len n)) args))))
(define (type-in env home of more args) (-> (SEnv sym sym sym (seq ST)) ST)
  (let* ((j (byte-at more 46 0))
         (head (if (< 0 j) (%slice more 0 j) more))
         (rest (if (< 0 j) (%slice more (+ j 1) (%byte-len more)) ""))
         (no-type (fn () (st-refuse env (cat (list of "." more " is no type"))))))
    (match (given (env-g env) home head (quote ()))
      ((SLink path n)
       (cond
         ((%eq? n "") (st-refuse env (cat (list of " exports no " head))))
         ((%eq? n "*") (if (%eq? rest "") (no-type) (type-in env path head rest args)))
         (else
           (let ((in (mod-env (env-g env) (mod-in (env-g env) path))))
             (cond
               ((not (%eq? rest "")) (type-within in (cat (list n "." rest)) (%byte-len n) args))
               ((%eq? (type-given (env-g env) (SLink path n) (quote ())) "") (no-type))
               (else (st-name in n args))))))))))
(define (names-given s) (-> (Stmt) (seq sym)) (match (stmt-at s) ((TsDecl _ n _ _) (list n)) (else (values-of s))))
(define (reached all from seen) (-> ((seq Stmt) (seq Stmt) (NameMap bool)) (NameMap bool))
  (let* ((now (fold ts-used seen from))
         (more (keep (fn (s) (any? (fn (n) (if (nm-has? now n) (not (nm-has? seen n)) #f)) (values-of s))) all)))
    (if (pair? more) (reached all more now) now)))
(define (imported g todo seen) (-> (Gl (seq sym) (NameMap bool)) (NameMap bool))
  (fold
    (fn (path seen)
      (if (if (nm-has? seen path) #t (not (nm-has? (gl-mods g) path)))
        seen
        (match (mod-in g path) ((SMod _ _ body _ _ _ _ _) (imported g (froms path body) (nm-add seen path))))))
    seen todo))
(define (cycle-errs g m) (-> (Gl SMod) (seq sym))
  (match m
    ((SMod path _ body _ _ _ _ _)
     (let ((given
             (keep (fn (s) (match s ((TsSpace _ _) #t) ((TsDecl kind _ _ _) (%eq? kind (quote enum))) (else #f)))
               (map stmt-at body))))
       (if (if (pair? given) (nm-has? (imported g (froms path body) (quote ())) path) #f)
         (list
           (err-at (mod-env g m)
             "this file is in a circle of imports, so its enum or namespace may be read while it is undefined: move it \
              to a file that imports nothing back"))
         (quote ()))))))
