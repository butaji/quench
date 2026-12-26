(define (IMPURE-FRONTS) (-> () (seq sym))
  (quote (lua-tree-asked lua-tree-walked lua-scope-kept js-tree-asked wasm-types-walked)))
(define (stage-job f) (-> (sym) (seq sym))
  (list (qx) (quote show) (quote stages) (%symcat "x." (%slice f 0 (%find f "-" 0)))
    (cat (list "qc/qx/check/stages/" f ".qc"))))
(define (impure-verdict r) (-> (Ran) (or sym bool))
  (if (ran? r)
    "a front-end that keeps its program in specialized code was accepted"
    (if (if (has-text? "impure " (err-of r)) (has-text? " run-time " (err-of r)) #f) #t (shorten (err-of r)))))
(define (accepted r) (-> (Ran) (or sym bool)) (if (ran? r) #t (shorten (err-of r))))
(define (stage-checker-laws) (-> () (seq Law))
  (let* ((img (image-of (outcome (run-one (native-job (quote checker))))))
         (check
           (fn (name body clear)
             (let* ((r (run-one (on-image img name (list (quote sample) (quote ()) body (quote ()) (quote stages)))))
                    (e (if (ran? r) (%sys-parse (out-of r)) (quote ())))
                    (row (kid e 0))
                    (faults (kid row 1)))
               (Law name
                 (if
                   (and (head-is? row (quote stage-evidence)) (= (len (all-kids row)) 2)
                     (if clear (%null? faults) (pair? faults)))
                   #t
                   "incorrect stage evidence"))))))
    (list (check (quote stage-unbound) (quote missing) #f) (check (quote stage-lift-unknown) (quote (%lift missing)) #f)
      (check (quote stage-bad-operand) (quote (%add 1 (quote text))) #f)
      (check (quote stage-closed) (quote (quote needs-type)) #t))))
(define (front-laws) (-> () (seq Law))
  (let ((rs (run-all (map stage-job (app (IMPURE-FRONTS) (quote (lua-used-up)))))))
    (app
      (map (fn (p) (Law (%symcat "front-refused-" (%car p)) (impure-verdict (%cdr p))))
        (zip (IMPURE-FRONTS) (take rs 5)))
      (%cons (Law (quote front-accepted-lua-used-up) (accepted (ran-nth rs 5))) (stage-checker-laws)))))
