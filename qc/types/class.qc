(data (SClass list)
  ((SClass = class)
   (name sym)
   (super (or nil Expr))
   (ctor (or nil Expr))
   (members (seq MemberDef))
   (tps (seq TParam))
   (given (seq Ty))
   (says (seq Ty))))
(define (class-of env c) (-> (SEnv Expr) SClass)
  (match c
    ((Class name super ctor ms _ _)
     (if (if (%null? name) #f (pair? ms))
       (match (said-of (%car ms))
         ((STaken tps head _)
          (let ((ts (if (%null? head) (quote ()) (arm TInter head (quote ())))))
            (SClass (word-text name) super ctor (map (fn (m) (iterating env m)) (%cdr ms)) tps
              (concat-map (fn (t) (match t ((TName _ args) args) (else (quote ())))) ts)
              (concat-map (fn (t) (arm TInter t (quote ()))) ts)))))
       (st-refuse env "a class without a name is not checked yet")))
    (else (st-refuse env "this is no class"))))
(define (ITERATOR) "[Symbol.iterator]")
(define (iterating env m) (-> (SEnv MemberDef) MemberDef)
  (match m
    ((MemberDef kind key v st kk _)
     (cond
       ((%eq kk 1)
        (let ((symbol (symbol-key env key)))
          (cond
            ((%eq? symbol "") (member-def kind (Text (one-name env key)) v st 0))
            ((str-is? kind (quote method)) (member-def kind (Text symbol) v st 0))
            (else (st-refuse env (cat (list symbol " needs to be a method")))))))
       ((symbol-name? (key-text key)) (st-refuse env "this name is kept for the symbol"))
       (else m)))
    (else m)))
(define (symbol-key env key) (-> (SEnv Expr) sym)
  (match key
    ((Member of name kind _)
     (if (if (%eq kind 0) (if (%eq? (name-asked of) (quote Symbol)) (%null? (env-bind env (quote Symbol))) #f) #f)
       (let ((n (key-text name)))
         (if (known-symbol? n)
           (cat (list "[Symbol." n "]"))
           (st-refuse env
             (cat (list "Symbol." n " changes how the language treats the object: it is not checked yet")))))
       ""))
    (else "")))
(define (known-symbol? n) (-> (sym) truth) (case n ((iterator asyncIterator dispose asyncDispose) #t) (else #f)))
(define (symbol-name? n) (-> (sym) truth) (if (has-at? "[Symbol." n 0) #t (has-at? "[@" n 0)))
(define (iterated g o) (-> (Gl ST) (or nil ST))
  (let ((m (mem-of g o (ITERATOR))))
    (if (%null? m)
      m
      (match (mem-type m)
        ((SFun tps ps ret _) (if (if (%null? tps) (%null? ps) #f) (iterator-gives g ret) (quote ())))
        (else (quote ()))))))
(define (iterator-gives g t) (-> (Gl ST) (or nil ST))
  (match t
    ((SRef n args)
     (case n ((Iterator) (kid-type args 0)) ((Generator IterableIterator) (ty-elem-of g t)) (else (quote ()))))
    (else (quote ()))))
(define (said-of m) (-> (MemberDef) STaken)
  (match m
    ((MemberDef _ _ v _ _ _)
     (if (%null? v) (sig-of (quote ())) (match v ((FuncExpr _ ps _ _ _ _ _ _) (sig-of ps)) (else (sig-of (quote ()))))))
    (else (sig-of (quote ())))))
(define (marked? ms key static w) (-> ((seq MemberDef) sym int sym) truth)
  (any?
    (fn (m)
      (match m
        ((MemberDef k at _ st _ _) (if (str-is? k w) (if (%eq st static) (%eq? (key-text at) key) #f) #f))
        (else #f)))
    ms))
(define (mark? kind) (-> (Word) truth)
  (case (word-text kind)
    ((private protected public readonly override optional sure class decorated auto) #t)
    (else #f)))
(define (hidden-name path class n w)
  (cond
    ((has-at? "#" n 0) (cat (list n "@" path "#" class)))
    ((%eq? w "") n)
    (else (cat (list w " " n "@" path "#" class)))))
(define (own-named env c n) (-> (SEnv SClass sym) sym)
  (match c
    ((SClass name super _ ms _ _ _)
     (cond
       ((marked? ms n 0 (quote private)) (hidden-name (path-of env) name n "private"))
       ((marked? ms n 0 (quote protected))
        (let ((was (protected-in env super n))) (if (%eq? was "") (hidden-name (path-of env) name n "protected") was)))
       (else (hidden-name (path-of env) name n ""))))))
(define (protected-in env super n) (-> (SEnv (or nil Expr) sym) sym)
  (if (if (%null? super) #t (not (%null? (library-super env super))))
    ""
    (match (super-far env super)
      ((ClassAt h c)
       (match c
         ((SClass _ up _ ms _ _ _) (if (marked? ms n 0 (quote protected)) (own-named h c n) (protected-in h up n))))))))
(define (path-of env) (match (env-mod env) ((SMod path _ _ _ _ _ _ _) path)))
(define (class-type env c) (-> (SEnv SClass) Ty)
  (match c
    ((SClass name super ctor ms tps given _)
     (let ((own
             (TObj
               (app (param-fields env c)
                 (concat-map
                   (fn (m)
                     (match m
                       ((MemberDef _ _ _ st _ _) (if (%eq st 0) (member-stated env c m) (quote ())))
                       (else (quote ()))))
                   ms)))))
       (if (%null? super) own (TInter (list own (TName (super-name env super) given))))))))
(define (super-name env super) (-> (SEnv Expr) sym)
  (match super
    ((Ident w _) (word-text w))
    ((TsInst x _) (super-name env x))
    (else (st-refuse env "a class extends a class by its name"))))
(define (self-name c) (-> (SClass) Ty)
  (match c ((SClass name _ _ _ tps _ _) (TName name (map (fn (p) (TName (tparam-name p) (quote ()))) tps)))))
(define (class-value env c) (-> (SEnv SClass) ST)
  (match c
    ((SClass _ _ _ ms _ _ _)
     (let ((own
             (st-ty env
               (TObj
                 (concat-map
                   (fn (m)
                     (match m
                       ((MemberDef _ _ _ st _ _) (if (%eq st 1) (member-stated env c m) (quote ())))
                       (else (quote ()))))
                   ms)))))
       (match own
         ((SObj held index)
          (let* ((made (ctor-type env c)) (all (nm-put held (ABSTRACT) (SMem (ABSTRACT) made 0 (METHOD)))))
            (SObj (if (pair? (unmade env c)) all (nm-put all "new()" (SMem "new()" made 0 (METHOD)))) index)))
         (else own))))))
(define (ctor-type env c) (-> (SEnv SClass) ST)
  (match c
    ((SClass _ super ctor _ tps given _)
     (if (if (%null? ctor) (not (%null? super)) #f)
       (let ((in (tparams-env env tps (quote ()))))
         (ctor-as env (tparam-pats in tps) (super-made env super) (map (fn (t) (st-ty in t)) given)
           (st-ty in (self-name c))))
       (st-ty env (TFn tps (map (fn (p) (item-stated env p 0)) (ctor-params c)) (self-name c) 0))))))
(define (ctor-as env tps f given self) (-> (SEnv (seq SPat) ST (seq ST) ST) ST)
  (match f
    ((SFun was ps _ _)
     (if (%eq (len was) (len given))
       (let ((b (fold (fn (r b) (match (%car r) ((SPat n _) (nm-put b n (%cdr r))))) (quote ()) (zip was given))))
         (SFun tps (concat-map (fn (p) (par-put (fn (x) (st-subst b x)) p)) ps) self (quote ())))
       (st-refuse env "the class it extends takes type arguments: say each of them")))
    (else (st-refuse env "the class it extends cannot be made"))))
(define (super-made env super) (-> (SEnv Expr) ST)
  (let ((made (library-super env super)))
    (if (%null? made) (match (super-far env super) ((ClassAt h c) (ctor-type h c))) made)))
(define (library-super env super) (-> (SEnv Expr) (or nil ST))
  (let ((n (super-name env super)))
    (case n
      ((Map Set)
       (let* ((t (type-named env n))
              (m (if (named-as? t (%symcat n "Constructor")) (mem-of (env-g env) t "new()") (quote ()))))
         (if (%null? m) m (mem-type m))))
      (else (quote ())))))
(define (HELD-NAME) "#held@lib#library")
(define (held-lib ms) (-> ((NameMap SMem)) (or nil ST))
  (let ((m (nm-or-nil ms (HELD-NAME)))) (if (%null? m) m (mem-type m))))
(define (as-object g t) (-> (Gl ST) ST)
  (match t
    ((SRef n _)
     (case n
       ((Map Set) (SObj (nm-put (library-mems g t) (HELD-NAME) (SMem (HELD-NAME) t 0 (READONLY))) (quote ())))
       (else t)))
    (else t)))
(define (library-mems g t) (-> (Gl ST) (NameMap SMem))
  (match t
    ((SRef q args)
     (fold (fn (p ms) (mems-with (library-mems g p) (mems-in ms)))
       (mems-stated (decl-env g q args) (concat-map (fn (t) (arm TObj t (quote ()))) (joined-types (decl-type g q))))
       (parents-of g t)))
    (else (quote ()))))
(define (member-stated env c m) (-> (SEnv SClass MemberDef) (seq TMem))
  (match m
    ((MemberDef kind key v st kk _)
     (match c
       ((SClass _ _ _ ms _ _ _)
        (let* ((n (key-text key))
               (shown (if (%eq st 0) (own-named env c n) n))
               (opt (if (marked? ms n st (quote optional)) 1 0)))
          (cond
            ((mark? kind) (quote ()))
            ((marked? ms n st (quote sure))
             (st-refuse env (cat (list "! says without a check that " n " is set: give it a value"))))
            ((str-is? kind (quote field))
             (list
               (TMem (quote prop) (member-key env n shown) (field-ty env n v) opt
                 (if (marked? ms n st (quote readonly)) 1 0))))
            ((str-is? kind (quote method))
             (list (TMem (quote method) (member-key env n shown) (method-ty env n v) 0 0)))
            ((str-is? kind (quote get))
             (list
               (TMem (quote get) (member-key env n shown)
                 (match (method-ty env n v)
                   ((TFn tps ps ret _) (TFn tps ps ret 0))
                   (else (TName (quote unknown) (quote ()))))
                 0
                 (if
                   (any?
                     (fn (x)
                       (match x
                         ((MemberDef k at _ s _ _)
                          (if (if (str-is? k (quote set)) (%eq s st) #f) (%eq? (key-text at) n) #f))
                         (else #f)))
                     ms)
                   1
                   0))))
            ((if (str-is? kind (quote abstract)) (abstract-is? v (quote get)) #f)
             (list
               (TMem (quote get) (member-key env n shown) (abstract-ty env v) 0
                 (if (any? (fn (x) (abstract-set? x n)) ms) 1 0))))
            ((if (abstract-set? m n)
               (any?
                 (fn (x)
                   (match x
                     ((MemberDef _ at v _ _ _) (if (%eq? (key-text at) n) (abstract-is? v (quote get)) #f))
                     (else #f)))
                 ms)
               #f)
             (quote ()))
            ((str-is? kind (quote abstract))
             (list
               (TMem (if (abstract-is? v (quote prop)) (quote prop) (quote method)) (member-key env n shown)
                 (abstract-ty env v) opt (if (marked? ms n st (quote readonly)) 1 0))))
            ((str-is? kind (quote set)) (quote ()))
            (else (st-refuse env "this member is not checked yet")))))))
    (else (quote ()))))
(define (member-key env n shown) (-> (SEnv sym sym) sym)
  (if (if (%eq? n shown) (not (symbol-name? n)) #f) (plain-key env n) shown))
(define (field-ty env n v) (-> (SEnv sym (or nil Expr)) Ty)
  (if (%null? v)
    (st-refuse env (cat (list "the field " n " needs a type")))
    (match v
      ((TsAs op _ ty)
       (if (%null? ty)
         (st-refuse env (cat (list "the field " n " needs a type")))
         (if (%eq? op (quote as)) (st-refuse env (cat (list "the field " n " needs a type"))) ty)))
      ((Num _) (TName (quote number) (quote ())))
      ((Str _ _) (TName (quote string) (quote ())))
      ((Template _) (TName (quote string) (quote ())))
      ((Bool _) (TName (quote boolean) (quote ())))
      ((New f _ _)
       (match f
         ((TsInst x ts)
          (match x
            ((Ident w _) (TName (word-text w) ts))
            (else (st-refuse env (cat (list "the field " n " needs a type"))))))
         ((Ident w _) (TName (word-text w) (quote ())))
         (else (st-refuse env (cat (list "the field " n " needs a type"))))))
      ((Arrow _ _ _ _ _ _) (method-ty env n v))
      ((FuncExpr _ _ _ _ _ _ _ _) (method-ty env n v))
      (else (st-refuse env (cat (list "the field " n " needs a type")))))))
(define (method-ty env n v) (-> (SEnv sym (or nil Expr)) Ty)
  (let ((f (if (%null? v) (Null) v)))
    (if (lambda? f)
      (match (sig-of (params-said f))
        ((STaken tps ret ps)
         (TFn tps (map (fn (p) (item-stated env p 0)) ps)
           (if (%null? ret) (st-refuse env (cat (list "the method " n " needs a return type"))) ret) 0)))
      (st-refuse env (cat (list n " is no method"))))))
(define (item-stated env p opt) (-> (SEnv Target int) TItem)
  (match p
    ((PropParam q) (item-stated env (param-inner q) opt))
    ((Rest q) (match (item-stated env q 0) ((TItem n ty _ _) (TItem n ty 0 1))))
    ((DefaultPat q v)
     (let ((x (bare-param q)))
       (if (untyped? x) (TItem (plain-name x) (field-ty env (plain-name x) v) 1 0) (item-stated env q 1))))
    ((Annot q ty o)
     (if (%null? ty)
       (item-stated env q o)
       (match q ((Rest _) (TItem (plain-name q) ty 0 1)) (else (TItem (plain-name q) ty (%or o opt) 0)))))
    (else (st-refuse env (cat (list "the parameter " (plain-name p) " needs a type"))))))
(define (param-inner p) (-> (Target) Target) (match p ((Annot q _ _) q) (else p)))
(define (param-words p) (-> (Target) (seq sym))
  (match p
    ((DefaultPat q _) (param-words q))
    ((PropParam q)
     (match q
       ((Annot _ ty _)
        (if (%null? ty)
          (quote ())
          (match ty ((TTuple is) (map (fn (i) (match i ((TItem w _ _ _) w))) is)) (else (quote ())))))
       (else (quote ()))))
    (else (quote ()))))
(define (bare-param p) (-> (Target) Target)
  (match p ((PropParam q) (param-inner q)) ((DefaultPat q v) (DefaultPat (bare-param q) v)) (else p)))
(define (ctor-params c) (-> (SClass) (seq Target))
  (match c
    ((SClass _ _ ctor _ _ _ _)
     (if (%null? ctor)
       (quote ())
       (match ctor ((FuncExpr _ ps _ _ _ _ _ _) (match (sig-of ps) ((STaken _ _ ps) ps))) (else (quote ())))))))
(define (param-fields env c) (-> (SEnv SClass) (seq TMem))
  (concat-map
    (fn (p)
      (let ((ws (param-words p)))
        (if (%null? ws)
          (quote ())
          (match (item-stated env p 0)
            ((TItem n ty opt _)
             (list
               (TMem (quote prop) (member-key env n (param-named env c n ws))
                 (if (%null? ty)
                   ty
                   (if (%eq opt 1)
                     (match p ((DefaultPat _ _) ty) (else (TUnion (list ty (TName (quote undefined) (quote ()))))))
                     ty))
                 0 (if (mem? (quote readonly) ws) 1 0))))))))
    (ctor-params c)))
(define (param-named env c n ws)
  (match c
    ((SClass name _ _ _ _ _ _)
     (hidden-name (path-of env) name n
       (if (mem? (quote private) ws) "private" (if (mem? (quote protected) ws) "protected" ""))))))
(define (class-found env n) (-> (SEnv sym) (seq SClass))
  (match (env-mod env)
    ((SMod _ _ _ _ vals _ _ _)
     (concat-map (fn (d) (match d ((SVal _ s) (match s ((ClassDecl c) (list (class-of env c))) (else (quote ()))))))
       (nm-get vals n (quote ()))))))
(data ClassAt (ClassAt (env SEnv) (of SClass)))
(define (class-far env n) (-> (SEnv sym) ClassAt)
  (let ((found (class-found env n))
        (g (env-g env))
        (none (fn () (st-refuse env (cat (list n " is no class of the program"))))))
    (if (pair? found)
      (ClassAt env (%car found))
      (match (env-mod env)
        ((SMod path _ _ _ _ links _ _)
         (let ((l (nm-get links n (quote ()))))
           (if (%null? l)
             (let ((far (mod-env g (mod-in g (if (inner-path? path) (outer-path path) "")))))
               (if (if (inner-path? path) #t (pair? (class-found far n))) (class-far far n) (none)))
             (match l
               ((SLink from name)
                (match (given g from name (quote ()))
                  ((SLink p k)
                   (if (if (%eq? k "") #t (%eq? k "*")) (none) (class-far (mod-env g (mod-in g p)) k)))))))))))))
(define (super-far env super) (-> (SEnv Expr) ClassAt) (class-far env (super-name env super)))
(define (tps-said c) (-> (Expr) (seq TParam))
  (match c
    ((Class _ _ _ ms _ _) (if (pair? ms) (match (said-of (%car ms)) ((STaken tps _ _) tps)) (quote ())))
    (else (quote ()))))
(define (class-decl-type g q pos ty) (-> (Gl sym int Ty) Ty)
  (match ty
    ((TLit c) (let ((env (with-pos (mod-env g (mod-in g (home-of q))) pos))) (class-type env (class-of env c))))
    (else ty)))
(define (abstract-ty env v) (-> (SEnv (or nil Expr)) Ty)
  (if (%null? v)
    (st-refuse env "an abstract member needs a type")
    (match v
      ((TsAs kind _ ty)
       (cond
         ((%null? ty) (st-refuse env "an abstract member needs a type"))
         ((case kind ((prop method get) #t) (else #f)) ty)
         (else
           (st-refuse env
             "a member without a body is an abstract field or method here: index signatures and setters alone are not \
              checked yet"))))
      (else (st-refuse env "an abstract member needs a type")))))
(define (abstract-is? v w) (-> ((or nil Expr) sym) truth)
  (if (%null? v) #f (match v ((TsAs kind _ _) (%eq? kind w)) (else #f))))
(define (abstract-set? m n) (-> (MemberDef sym) truth)
  (match m
    ((MemberDef kind at v _ _ _)
     (if (str-is? kind (quote abstract)) (if (%eq? (key-text at) n) (abstract-is? v (quote set)) #f) #f))
    (else #f)))
(define (kind-names c w) (-> (SClass sym) (seq sym))
  (match c
    ((SClass _ _ _ ms _ _ _)
     (concat-map
       (fn (m)
         (match m
           ((MemberDef k key _ st _ _) (if (if (str-is? k w) (%eq st 0) #f) (list (key-text key)) (quote ())))
           (else (quote ()))))
       ms))))
(define (made-names c) (-> (SClass) (seq sym))
  (app (concat-map (fn (p) (if (%null? (param-words p)) (quote ()) (list (plain-name (bare-param p))))) (ctor-params c))
    (concat-map (fn (w) (kind-names c w)) (quote (method field get)))))
(define (unmade env c) (-> (SEnv SClass) (seq sym))
  (match c
    ((SClass _ super _ _ _ _ _)
     (let ((made (nm-set-of (made-names c)))
           (above
             (if (if (%null? super) #t (not (%null? (library-super env super))))
               (quote ())
               (match (super-far env super) ((ClassAt h c) (unmade h c))))))
       (app (kind-names c (quote abstract)) (keep (fn (n) (not (nm-has? made n))) above))))))
