(define (unit-compiler spec lower table names links helpers)
  (->
    ((-> ((seq Term) (seq (seq Term)) int) Term)
     (-> (Term int int int (seq sym)) Term)
     (seq Term)
     (seq (pair sym (seq sym)))
     (NameMap (seq (seq Term)))
     (seq (seq Term)))
    (-> ((seq Term) (-> () int) (-> () int) int) Term))
  (fn (unit next code-at level)
    (let ((code (spec table (unit-facts names unit) level)))
      (if (head-is? code (quote refused))
        (quote ())
        (let* ((from (code-at))
               (at (next))
               (low
                 (lower
                   (list (quote world)
                     (%cons (quote proven) (app helpers (%cdr (rows-in links code (%cons (quote ()) (quote ()))))))
                     code)
                   (%state) at from (quote ()))))
          (entered low (%eq at (next))
            (fn () ((unit-compiler spec lower table names links helpers) unit next code-at level))))))))
;; Code is made for the place where it will lie. Where other code took that place meanwhile, the unit is made anew: its
;; program is not kept for that, because it would lie there while its code is printed.
;; A value without a kind is a fault of ours: the program stops and says which, it doesn't go on without the code.
(define (entered low free again) (-> (Term truth (-> () Term)) Term)
  (cond
    ((head-is? low (quote refused))
     (if (kindless-fault? (kid low 1))
       (begin (%sys-out 2 (%symcat "quench: " (%symcat (%sys-show (kid low 1)) "\n"))) (%exit 70))
       (quote ())))
    (free (%sys-emit low))
    (else (again))))
(define (kindless-fault? why) (if (head-is? why (quote no-kind)) #t (head-is? why (quote value-without-a-kind))))
(define (unit-facts names unit) (-> ((seq (pair sym (seq sym))) (seq Term)) (seq (seq Term)))
  (cond
    ((%null? names) (if (%null? unit) (quote ()) (unit-arity-error "extra unit input")))
    ((%null? unit) (unit-arity-error "missing unit input"))
    (else
      (let ((n (%car names)))
        (%cons (%cons (%car n) (%cons (%car unit) (%cdr n))) (unit-facts (%cdr names) (%cdr unit)))))))
(define (unit-arity-error why) (begin (%sys-out 2 why) (%exit 1)))
(define (row-name r i) (text-or-empty (nth r i)))
(define (row-fn? r) (%eq? (nth r 1) (quote fn)))
(define (rows-in links t got)
  (cond
    ((pair? t) (if (%eq? (%car t) (quote quote)) got (rows-in links (%car t) (rows-in links (%cdr t) got))))
    ((sym? t)
     (row-named links t
       (let ((ops (stack-ops t (quote ()))))
         (if (pair? ops) (fold (fn (x more) (row-named links x more)) got ops) got))))
    (else got)))
(define (row-named links x got)
  (-> ((NameMap (seq (seq Term))) sym (pair (NameMap bool) (seq (seq Term)))) (pair (NameMap bool) (seq (seq Term))))
  (fold
    (fn (r more)
      (let ((name (row-name r 0)))
        (if (nm-get (%car more) name #f)
          more
          (let ((with (%cons (nm-put (%car more) name #t) (%cons r (%cdr more)))))
            (if (row-fn? r) (rows-in links (nth r 5) with) with)))))
    got (nm-or-nil links x)))
