(define (PROMISE) (quote Promise))
(define (promise-of t) (SRef (PROMISE) (list t)))
(define (promise? t) (-> (ST) truth) (match t ((SRef n args) (if (%eq? n (PROMISE)) (pair? args) #f)) (else #f)))
(define (awaited g t) (-> (Gl ST) ST)
  (let ((ps (parts g t)))
    (if (any? promise? ps)
      (uni (map (fn (p) (match p ((SRef _ args) (if (promise? p) (awaited g (%car args)) p)) (else p))) ps))
      t)))
(define (never-promise? g t) (-> (Gl ST) truth) (not (any? promise? (parts g t))))
(define (library-var? n) (-> (sym) truth) (if (has-at? "lib" n 0) (case (%symbyte n 3) ((35 39) #t) (else #f)) #f))
(define (odd-of gen async) (-> (int int) int) (+ async (+ gen gen)))
(define (odd-out env body expr odd rty want ps) (-> (SEnv (seq Stmt) int int (or nil Ty) (or nil ST) (seq Target)) SOut)
  (cond
    ((%eq odd 0) (body-out env body expr rty want ps))
    ((%eq odd 3) (made-out env body rty #t))
    ((%eq odd 2) (made-out env body rty #f))
    ((%null? rty)
     (match (body-out env body expr rty (if (%null? want) want (awaited (env-g env) want)) ps)
       ((SOut t _) (SOut (promise-of (awaited (env-g env) t)) (quote ())))))
    (else
      (let* ((t (st-ty env rty)) (x (promised env t)))
        (begin (st-ended env body expr (Resolves x) x) (SOut t (quote ())))))))
(define (promised env t) (-> (SEnv ST) ST)
  (if (promise? (st-open (env-g env) t)) (awaited (env-g env) t) (st-refuse env "an async function gives a Promise")))
(define (made-out env body rty later) (-> (SEnv (seq Stmt) (or nil Ty) truth) SOut)
  (if (%null? rty) (st-refuse env "a generator needs a return type") (items-out env body (st-ty env rty) later)))
(define (items-out env body t later) (-> (SEnv (seq Stmt) ST truth) SOut)
  (match (st-open (env-g env) t)
    ((SRef n args)
     (if
       (if (pair? args)
         (if later
           (case n ((AsyncGenerator AsyncIterable) #t) (else #f))
           (case n ((Generator Iterable IterableIterator) #t) (else #f)))
         #f)
       (let* ((whole (case n ((Generator AsyncGenerator) #t) (else #f)))
              (r (if whole (kid-type args 1) ST-VOID))
              (ends (if (is? r (quote void)) ST-UNDEF r))
              (sent (if whole (kid-type args 2) ST-ANY)))
         (begin
           (st-ended env body 0 (if later (MakesLater (%car args) ends sent) (Makes (%car args) ends sent))
             (if (is? r (quote unknown)) ST-VOID r))
           (SOut t (quote ()))))
       (st-refuse env
         (if later
           "an async generator gives an AsyncGenerator or an AsyncIterable"
           "a generator gives a Generator or an Iterable"))))
    (else (st-refuse env "a generator gives a Generator or an Iterable"))))
(define (later-items env t) (-> (SEnv ST) ST)
  (let ((found (st-same-ref (env-g env) (quote AsyncIterable) t)))
    (if (if (%eq (len found) 1) (%eq (len (parts (env-g env) t)) 1) #f)
      (match (ways-first found) ((SRef _ args) (if (pair? args) (%car args) ST-ANY)) (else ST-ANY))
      (awaited (env-g env) (st-items env t)))))
(define (st-yield env x star) (-> (SEnv Expr int) ST)
  (match (env-give env)
    ((Makes t _ sent)
     (if (%eq star 1)
       (let ((from (st-of env x (quote ())))) (begin (st-must env (st-items env from) t) (ends-of from)))
       (begin (st-check env x t) (sent-in sent))))
    ((MakesLater t _ sent)
     (begin
       (st-must env (if (%eq star 1) (later-items env (st-of env x (quote ()))) (awaited (env-g env) (st-of env x t)))
         t)
       (if (%eq star 1) ST-ANY (sent-in sent))))
    (else (st-refuse env "yield stands outside a generator"))))
(define (sent-in t) (-> (ST) ST) (uni (list t ST-UNDEF)))
(define (ends-of t) (-> (ST) ST)
  (match t ((SRef n args) (if (%eq? n (quote Generator)) (kid-type args 1) ST-ANY)) (else ST-ANY)))
(define (forged? n at) (-> (sym int) truth) (if (< at 0) #f (< at (byte-at n 35 at))))
(define (plain-key env n) (-> (SEnv sym) sym)
  (cond
    ((if (symbol-name? n) #t (forged? n (byte-at n 64 0)))
     (st-refuse env "this name is kept for symbols and private members"))
    ((%eq? n "__proto__") (st-refuse env "__proto__ changes what the object inherits"))
    ((%eq? n "then") (st-refuse env "await takes any object with then for a promise: name the field something else"))
    (else n)))
(define (st-fill env a t) (-> (SEnv Target ST) int)
  (let ((g (env-g env)))
    (match a
      ((DefaultTarget x v) (st-fill env x (uni (list (without g t (quote (undefined))) (st-of env v (quote ()))))))
      ((ArrTarget items others)
       (let* ((ts (tuple-items g (gapless g t)))
              (each-is (if (%null? ts) (uni (list ST-GAP (st-items env t))) ST-UNDEF)))
         (begin
           (fill-items env items ts each-is)
           (if (%null? others)
             0
             (st-fill env others
               (SRef (quote Array) (list (if (%null? ts) (st-items env t) (all-items (items-past ts items))))))))))
      ((ObjTarget props others)
       (if (%null? others)
         (each
           (fn (p)
             (match p
               ((PropTarget key x kk v)
                (let ((had
                        (if (%le kk 0)
                          (st-field env (gapless g t) (key-text key) #f)
                          (st-refuse env "computed names are not checked yet"))))
                  (st-fill env x
                    (if (%null? v) had (uni (list (without g had (quote (undefined))) (st-of env v (quote ()))))))))))
           props)
         (st-fill env others
           (rest-of-object env t
             (concat-map (fn (p) (match p ((PropTarget key _ kk _) (rest-key env key kk)))) props)))))
      (else (begin (st-must env t (slot-of env a)) 0)))))
(define (fill-items env items ts each-is) (-> (SEnv (seq (or (lits #f) Target)) (seq ST) ST) int)
  (if (pair? items)
    (let ((a (%car items)))
      (begin
        (if (pair? a) (st-fill env a (if (pair? ts) (item-read (%car ts)) each-is)) 0)
        (fill-items env (%cdr items) (items-past ts (list a)) each-is)))
    0))
(define (fill-want env a) (-> (SEnv Target) (or nil ST))
  (match a
    ((ArrTarget items others)
     (if
       (if (%null? others)
         (all?
           (fn (x)
             (if (pair? x) (match x ((IdentTarget _ _) #t) ((Bound _) #t) ((MemberTarget _ _ _ _) #t) (else #f)) #f))
           items)
         #f)
       (STup (map (fn (x) (if (pair? x) (slot-of env x) ST-NEVER)) items) 0)
       (quote ())))
    (else (quote ()))))
(define (rest-key env key kk) (-> (SEnv Expr int) (seq sym))
  (if (%le kk 0) (list (key-text key)) (st-refuse env "computed names are not checked yet")))
(define (rest-of-object env t names) (-> (SEnv ST (seq sym)) ST)
  (match (st-open (env-g env) t)
    ((SUni ts) (uni (map (fn (x) (rest-of-object env x names)) ts)))
    (else
      (match (st-spread env t)
        ((SObj ms index)
         (let ((out (nm-set-of names)))
           (SObj (mems-of (keep (fn (m) (not (nm-has? out (mem-name m)))) (mems-in ms))) index)))
        (else (st-refuse env "only a plain object has a rest"))))))
(define (st-assign-if env op t v) (-> (SEnv sym Target Expr) ST)
  (let* ((g (env-g env)) (x (st-target env t)) (put (st-check env v (slot-of env t))))
    (uni
      (list put
        (case op
          ((&&=) (filtered g (IsTrue) #f x))
          ((||=) (filtered g (IsTrue) #t x))
          (else (without g x (quote (undefined null)))))))))
(define (iterator-of env t) (-> (SEnv ST) ST)
  (SFun (quote ()) (quote ()) (SRef (quote IterableIterator) (list (st-items env t))) (quote ())))
(define (assigns? env f args) (-> (SEnv Expr (seq Expr)) truth)
  (match f
    ((Member of key kind _)
     (if (if (%eq kind 0) (if (%eq? (key-text key) (quote assign)) (%eq? (name-asked of) (quote Object)) #f) #f)
       (if (%null? (env-bind env (quote Object))) (if (pair? args) (not (any? spread? args)) #f) #f)
       #f))
    (else #f)))
(define (st-assigned env to from) (-> (SEnv Expr (seq Expr)) ST)
  (match to
    ((Object _ _)
     (st-of env
       (Object (concat-map (fn (e) (match e ((Object ps _) ps) (else (list (SpreadProp e 0))))) (%cons to from)) 0)
       (quote ())))
    (else
      (if (lambda? to)
        (fun-extended env (st-of env to (quote ())) from)
        (begin
          (each
            (fn (e)
              (match e
                ((Object ps _) (each (fn (p) (put-one env to p)) ps))
                (else
                  (st-refuse env
                    "Object.assign onto a value takes object literals: another object could hold more fields than its \
                     type says"))))
            from)
          (st-of env to (quote ())))))))
(define (put-one env to p) (-> (SEnv Expr Prop) ST)
  (match p
    ((Prop key v kk kind)
     (if (if (%le kk 0) (if (str-is? kind (quote get)) #t (str-is? kind (quote set))) #t)
       (st-refuse env "Object.assign onto a value takes plain fields")
       (st-of env (Assign (Word (quote =)) (MemberTarget to key 0 0) v 0) (quote ()))))
    (else (st-refuse env "Object.assign onto a value takes plain fields"))))
(define (fun-extended env f from) (-> (SEnv ST (seq Expr)) ST)
  (match
    (st-of env (Object (concat-map (fn (e) (match e ((Object ps _) ps) (else (list (SpreadProp e 0))))) from) 0)
      (quote ()))
    ((SObj ms index)
     (if (any? (fn (m) (case (mem-name m) ((name length prototype arguments caller) #t) (else #f))) (mems-in ms))
       (st-refuse env "a function keeps name and length to itself: name the field something else")
       (SObj (nm-put ms "()" (SMem "()" f 0 (METHOD))) index)))
    (else (st-refuse env "Object.assign onto a function takes object literals"))))
(define (number-items g t) (-> (Gl ST) (seq ST))
  (match (ways-first (st-same-ref g (quote TypedArray) t)) ((SRef _ args) (list (kid-type args 0))) (else (quote ()))))
(define (own-item g t k) (-> (Gl ST ST) (or nil ST))
  (match k
    ((SLit k n) (if (%eq? k (quote number)) (let ((m (mem-of g t n))) (if (%null? m) m (mem-read m))) (quote ())))
    (else (quote ()))))
(define (empties? env t v) (-> (SEnv Target Expr) truth)
  (match t
    ((MemberTarget of key kind _)
     (if (if (%eq kind 0) (if (%eq? (key-text key) (quote length)) (%eq? (key-text v) "0") #f) #f)
       (match (st-open (env-g env) (st-of env of (quote ()))) ((SRef n _) (%eq? n (quote Array))) (else #f))
       #f))
    (else #f)))
(define (matches-of env f args) (-> (SEnv Expr (seq Expr)) (seq ST))
  (match f
    ((Member of key kind _)
     (if (if (if (%eq kind 0) (%eq? (key-text key) (quote match)) #f) (pair? args) #f)
       (match (%car args)
         ((RegExp _ flags)
          (if (all-sub? env (st-of env of (quote ())) ST-STR)
            (list
              (if (<= 0 (%find (word-text flags) "g" 0))
                (SRef (quote Array) (list ST-STR))
                (SRef (quote RegExpMatch) (quote ()))))
            (quote ())))
         (else (quote ())))
       (quote ())))
    (else (quote ()))))
(define (right-side env left b want) (-> (SEnv ST Expr (or nil ST)) ST)
  (if (if (bare-empty? b (quote ())) (not (%null? (tried (fn () (st-check env b left))))) #f) left (st-of env b want)))
(define (symbol-called env t n) (-> (SEnv ST sym) ST)
  (if (%eq? n (ITERATOR)) (iterator-of env t) (st-field env t n #t)))
(define (rests-open g t) (-> (Gl ST) ST)
  (match t
    ((SFun tps ps ret pred)
     (if (any? far-rest? ps)
       (SFun tps (concat-map (fn (p) (if (far-rest? p) (par-put (fn (x) (st-open g x)) p) (list p))) ps) ret pred)
       t))
    (else (if (named-as? t (quote At)) (st-open g t) t))))
(define (far-rest? p) (-> (SPar) truth) (if (par-many? p) (key-form? (par-raw p)) #f))
(define (enum-named env of key) (-> (SEnv Expr Expr) (or nil ST))
  (match of
    ((Ident w _)
     (let* ((n (word-text w)) (q (if (%null? (env-bind env n)) (type-home env n) "")))
       (if (if (%eq? q "") #t (not (match (decl-of (env-g env) q) ((SDecl _ kind _ _ _) (%eq? kind (quote enum))))))
         (quote ())
         (match (st-open (env-g env) (st-of env of (quote ())))
           ((SObj ms _) (names-valued env (mems-in ms) (st-of env key (quote ()))))
           (else (quote ()))))))
    (else (quote ()))))
(define (names-valued env ms k) (-> (SEnv (seq SMem) ST) (or nil ST))
  (cond
    ((is? k (quote never)) (quote ()))
    ((not (all-sub? env k ST-NUM)) (quote ()))
    ((all-sub? env k (uni (map mem-type ms)))
     (uni
       (concat-map (fn (m) (if (all-sub? env (mem-type m) k) (list (SLit (quote string) (mem-name m))) (quote ())))
         ms)))
    (else (uni (list ST-STR ST-UNDEF)))))
(define (replaced-by? env f args) (-> (SEnv Expr (seq Expr)) truth)
  (match f
    ((Member of key kind _)
     (if (if (%eq kind 0) (case (key-text key) ((replace replaceAll) #t) (else #f)) #f)
       (if (pair? args)
         (let ((more (%cdr args)))
           (if (pair? more) (if (%null? (%cdr more)) (groups-given? env of (%car args) (%car more)) #f) #f))
         #f)
       #f))
    (else #f)))
(define (groups-given? env of what by) (-> (SEnv Expr Expr Expr) truth)
  (match what
    ((RegExp body _)
     (let ((n (if (lambda? by) (sure-groups (word-text body) 0 0 #f) -1)))
       (if (if (< n 1) #t (not (all-sub? env (st-of env of (quote ())) ST-STR)))
         #f
         (begin
           (st-check env by
             (SFun (quote ())
               (app (repeat-onto (+ n 1) (SPar (quote match) ST-STR 0 0) (quote ()))
                 (list2 (SPar (quote at) ST-NUM 0 0) (SPar (quote whole) ST-STR 0 0)))
               ST-STR (quote ())))
           #t))))
    (else #f)))
(define (sure-groups s i n among) (-> (sym int int truth) int)
  (if (not (< i (%byte-len s)))
    n
    (let ((c (%symbyte s i)) (next (%symbyte s (+ i 1))))
      (cond
        ((%eq c 92) (sure-groups s (+ i 2) n among))
        (among (sure-groups s (+ i 1) n (not (%eq c 93))))
        ((%eq c 91) (sure-groups s (+ i 1) n #t))
        ((%eq c 124) -1)
        ((%eq c 40)
         (if (%eq next 63)
           (if (%eq (%symbyte s (+ i 2)) 58) (sure-groups s (+ i 3) n #f) -1)
           (sure-groups s (+ i 1) (+ n 1) #f)))
        ((%eq c 41) (case next ((63 42 123) -1) (else (sure-groups s (+ i 1) n #f))))
        (else (sure-groups s (+ i 1) n #f))))))
(define (st-satisfied env x goal) (-> (SEnv Expr ST) ST)
  (let ((t (st-of env x goal)) (g (env-g env)))
    (cond
      ((all-sub? env t goal) t)
      ((all-sub? env t (seen-loosely g (st-open g goal) t)) t)
      (else (st-must env t goal)))))
(define (whole-spread? e) (-> (Expr) truth)
  (match e
    ((Object ps _)
     (all?
       (fn (p)
         (match p
           ((Prop _ _ kk kind) (if (%le kk 0) (not (if (str-is? kind (quote get)) #t (str-is? kind (quote set)))) #f))
           (else #f)))
       ps))
    ((Cond _ a b) (if (whole-spread? a) (whole-spread? b) #f))
    ((Logical op _ b _) (if (str-is? op (quote &&)) (whole-spread? b) #f))
    (else #f)))
(define (spread-whole env have open t) (-> (SEnv (NameMap SMem) (or nil SIdx) ST) ST)
  (let* ((_
           (if (any? (fn (m) (< (READONLY) (mem-hold m))) (mems-in have))
             (st-refuse env "a spread after a method that uses this could replace what it reads: put it first")
             t))
         (ways
           (map
             (fn (p)
               (match p
                 ((SObj ms _) (mems-in ms))
                 (else
                   (if (if (never-true? p) #t (primitive? (kind-of (env-g env) p)))
                     (quote ())
                     (st-refuse env "only a plain object can be spread into one")))))
             (parts (env-g env) t)))
         (all (concat-map identity ways))
         (n (len ways)))
    (SObj
      (fold
        (fn (m out)
          (nm-put out (mem-name m)
            (spread-over env (nm-or-nil have (mem-name m)) (keep (fn (x) (%eq? (mem-name x) (mem-name m))) all)
              (mem-name m) n)))
        have all)
      open)))
(define (spread-over env had ms name n) (-> (SEnv (or nil SMem) (seq SMem) sym int) SMem)
  (let ((t (uni (map mem-type ms)))
        (sure (if (%eq (len ms) n) (all? (fn (m) (match m ((SMem _ _ opt _) (%eq opt 0)))) ms) #f)))
    (if (%null? had)
      (if sure (SMem name t 0 (WRITABLE)) (SMem name (uni (list t ST-UNDEF)) 1 (WRITABLE)))
      (match had
        ((SMem _ x opt _)
         (cond (sure (SMem name t 0 (WRITABLE))) (else (SMem name (uni (list x t)) opt (WRITABLE)))))))))
(define (fresh-filled f args) (-> (Expr (seq Expr)) (seq Expr))
  (match f
    ((Member of key kind _)
     (if
       (if (%eq kind 0)
         (if (%eq? (key-text key) (quote fill))
           (if (pair? args) (if (%null? (%cdr args)) (not (spread? (%car args))) #f) #f)
           #f)
         #f)
       (match of
         ((New c given _)
          (if
            (if (match c ((TsInst x _) (just-ident? x (quote Array))) (else (just-ident? c (quote Array))))
              (if (pair? given) (if (%null? (%cdr given)) (not (spread? (%car given))) #f) #f)
              #f)
            (list c (%car given))
            (quote ())))
         (else (quote ())))
       (quote ())))
    (else (quote ()))))
(define (filled-type env f args) (-> (SEnv Expr (seq Expr)) ST)
  (let* ((found (fresh-filled f args))
         (said
           (if (pair? found)
             (match (%car found) ((TsInst _ ts) (map (fn (t) (st-ty env t)) ts)) (else (quote ())))
             (quote ()))))
    (begin
      (st-must env (st-of env (Ident (Word (quote Array)) 0) (quote ())) (SRef (quote ArrayConstructor) (quote ())))
      (if (pair? found) (each (fn (n) (begin (st-check env n ST-NUM) 0)) (%cdr found)) 0)
      (SRef (quote Array)
        (list
          (uni
            (map
              (fn (a)
                (if (pair? said) (begin (st-check env a (%car said)) (%car said)) (widened (st-of env a (quote ())))))
              args)))))))
(define (needs-none? t) (-> (ST) truth)
  (match t
    ((SRef n _)
     (case n
       ((Math JSON Console NumberConstructor StringConstructor ObjectConstructor ArrayConstructor DateConstructor) #t)
       (else #f)))
    (else #f)))
(define (makes-symbol? v) (-> ((or nil Expr)) truth)
  (if (%null? v) #f (match v ((Call f _ _) (just-ident? f (quote Symbol))) (else #f))))
(define (unique-key env n) (-> (SEnv sym) sym) (cat (list "[@" n " of " (path-of env) "]")))
(define (own-symbol env n v t) (-> (SEnv sym Expr ST) ST)
  (if
    (if (makes-symbol? v)
      (any? (fn (d) (match d ((SVal pos _) (%eq pos (env-pos env)))))
        (match (env-mod env) ((SMod _ _ _ _ vals _ _ _) (nm-get vals n (quote ())))))
      #f)
    (if (unique-here? env n) (SLit (quote symbol) (unique-key env n)) t)
    t))
(define (just-ident? e n) (-> (Expr sym) truth) (match e ((Ident w _) (%eq? (word-text w) n)) (else #f)))
(define (names-itself? n e) (-> (sym data) truth)
  (if (pair? e) (any? (fn (x) (names-itself? n x)) (all-kids e)) (%eq? e n)))
