(data Proof (Proof (lang sym) (name sym) (residual sym) (twin sym)))
(define (PROOFS) (-> () sym) (quote target/jones-proof/))
(define (PROVEN-FILES) (-> () (seq sym))
  (app (JONES)
    (map (fn (f) (%symcat "qc/qx/check/proof/" (%slice f 0 (- (%byte-len f) 3))))
      (keep (fn (f) (ends? (quote .qc) f)) (folder-names "qc/qx/check/proof/")))))
(define (lean-job args) (-> ((seq sym)) (seq sym)) (app (list "env" (%symcat "LEAN_PATH=" (PROOFS)) "lean") args))
(define (proof-path name lang ext) (-> (sym sym sym) sym) (cat (list (PROOFS) (base-name name) "-" lang ext)))
(define (own-call t own?) (-> (data (-> (data) bool)) data)
  (if (%eq? (%kind t) (quote list))
    (cond
      ((%eq? (%car t) (quote quote)) (quote ()))
      ((own? (%car t)) t)
      (else (let ((c (own-call (%car t) own?))) (if (%null? c) (own-call (%cdr t) own?) c))))
    (quote ())))
(define (on-input twin) (-> (data) data)
  (let* ((names (nm-set-of (map (fn (b) (text-or-empty (kid b 0))) (all-kids (kid twin 1)))))
         (c (own-call (kid twin 2) (fn (x) (nm-has? names (text-or-empty x))))))
    (%cons (kid c 0) (%cons (quote x) (kids-from c 2)))))
(define (proof-files name) (-> (sym) (seq Proof))
  (let ((twin (proof-path name (quote twin) ".qc")))
    (list (Proof (quote qc) name (proof-path name (quote qc) ".p1") (proof-path name (quote qc) ".twin"))
      (Proof (quote lua) name (proof-path name (quote lua) ".p1") twin)
      (Proof (quote js) name (proof-path name (quote js) ".p1") twin))))
(define (self-job img name twin) (-> (sym sym data) (seq (or sym int)))
  (on-image img (%symcat "proof-" (base-name name))
    (list (quote mix) (EVAL-ON-PROG)
      (program-in (list (quote let) (kid twin 1) (list (quote fn) (quote (x)) (on-input twin)))))))
(define (residual-jobs names lang) (-> ((seq sym) sym) (seq (seq (or sym int))))
  (map (fn (n) (list (qx) (quote show) (quote p1) (cat (list n "." lang)))) names))
(define (keep-residuals! names lang rs) (-> ((seq sym) sym (seq Ran)) bool)
  (all? (fn (p) (wrote? (proof-path (%car p) lang ".p1") (out-of (%cdr p)))) (zip names rs)))
(define (checked-batch? rs n) (-> ((seq Ran) int) bool) (if (< 0 n) (if (= (len rs) n) (all? ran? rs) #f) #f))
(define (standard-axioms theorem) (-> (sym) sym)
  (cat (list "'" theorem "' depends on axioms: [propext, Classical.choice, Quot.sound]")))
(define (starts-axioms) (-> () sym) "'starts' does not depend on any axioms")
(define (checked-proof? cert checked) (-> (Ran Ran) bool)
  (cond
    ((not (ran? cert)) #f)
    ((%eq? (out-of cert) "") #f)
    ((not (ran? checked)) #f)
    ((any? (fn (s) (has-text? "sorry" s)) (list (out-of checked) (err-of checked) (err-of cert))) #f)
    (else
      (let ((lines (map text (split-lines (bytes (out-of checked))))))
        (cond
          ((not (= (len lines) 2)) #f)
          ((not (%eq? (text-nth lines 0) (standard-axioms "optimal"))) #f)
          ((%eq? (text-nth lines 1) (starts-axioms)) #t)
          (else (if (%eq? (text-nth lines 1) (standard-axioms "starts")) #t #f)))))))
(define (proof-validation-laws) (-> () (seq Law))
  (let* ((axioms (cat (list (standard-axioms "optimal") (nl) (starts-axioms))))
         (cert (Ran 0 0 "proof" "" 0))
         (ok (Ran 0 0 axioms "" 0))
         (bad (Ran 1 0 axioms "Lean error" 0)))
    (list (Law (quote jones-proof-checked) (if (checked-proof? cert ok) #t "rejected a successful check"))
      (Law (quote jones-proof-no-start)
        (if (checked-proof? cert (Ran 0 0 (standard-axioms "optimal") "" 0)) "accepted missing entry proof" #t))
      (Law (quote jones-proof-no-cost)
        (if (checked-proof? cert (Ran 0 0 (starts-axioms) "" 0)) "accepted missing cost proof" #t))
      (Law (quote jones-proof-empty) (if (law-ok? (unproven "qc" (quote ()) 0)) "accepted empty proof suite" #t))
      (Law (quote jones-proof-failed-row)
        (if (law-ok? (unproven "qc" (list (%cons "qc" #f)) 1)) "accepted failed proof" #t))
      (Law (quote jones-proof-extra-axiom)
        (if
          (checked-proof? cert
            (Ran 0 0
              (cat
                (list (standard-axioms "optimal") (nl)
                  "'starts' depends on axioms: [propext, Classical.choice, Quot.sound, other]"))
              "" 0))
          "accepted unsupported entry axiom"
          #t))
      (Law (quote jones-proof-cert) (if (checked-proof? bad ok) "accepted failed certificate generation" #t))
      (Law (quote jones-proof-lean) (if (checked-proof? cert bad) "accepted failed Lean process" #t))
      (Law (quote jones-proof-incomplete) (if (checked-batch? (list ok) 2) "accepted missing results" #t))
      (Law (quote jones-proof-sorry) (if (checked-proof? cert (Ran 0 0 axioms "sorry" 0)) "accepted sorry" #t))
      (Law (quote jones-proof-duplicate)
        (if (checked-proof? cert (Ran 0 0 (cat (list axioms (nl) (starts-axioms))) "" 0))
          "accepted duplicate entry evidence"
          #t))
      (Law (quote jones-proof-conflict)
        (if (checked-proof? cert (Ran 0 0 (cat (list axioms (nl) "'optimal' depends on axioms: [other]")) "" 0))
          "accepted conflicting cost evidence"
          #t))
      (Law (quote jones-proof-embedded)
        (if (checked-proof? cert (Ran 0 0 (%symcat "error " axioms) "" 0)) "accepted embedded text" #t)))))
(define (proof-row p) (-> ((pair Proof (pair Ran Ran))) (pair sym bool))
  (match (%car p)
    ((Proof lang name _ _)
     (let* ((cert (%car (%cdr p))) (checked (%cdr (%cdr p))) (verified (checked-proof? cert checked)))
       (match cert
         ((Ran status _ why _ _)
          (begin
            (say
              (list lang " " (base-name name)
                (if verified
                  " proven"
                  (cat
                    (list " not proven: "
                      (if (= status 0)
                        (cat (list "Lean refused " (proof-path name lang ".lean")))
                        (if (= status 2) (last-text why) (outcome cert))))))))
            (%cons lang verified))))))))
(define (unproven lang rows n) (-> (sym (seq (pair sym bool)) int) Law)
  (let ((ns (map (fn (r) (%cdr r)) (keep (fn (r) (%eq? (%car r) lang)) rows)))
        (row (cat (list "jones-" lang "-unproven"))))
    (if (and (< 0 n) (= (len ns) n))
      (closed-law row (len (keep (fn (verified) (not verified)) ns)))
      (Law row "missing proof results"))))
(define (check-certificates ps n)
  (let ((certs
          (run-all
            (map
              (fn (p)
                (match p
                  ((Proof lang _ residual twin)
                   (lean-job
                     (app (list "--run" "proof/Extract.lean" residual twin)
                       (if (%eq? lang (quote js)) (list "doubles") (quote ())))))))
              ps))))
    (cond
      ((not (= (len certs) (len ps))) (list (Law (quote jones-certificates) "missing certificate results")))
      ((not
         (all?
           (fn (p)
             (match (%car p)
               ((Proof lang name _ _)
                (wrote? (proof-path name lang ".lean") (if (ran? (%cdr p)) (out-of (%cdr p)) "()")))))
           (zip ps certs)))
       (list (Law (quote jones-certificates) "could not write certificate")))
      (else
        (let* ((checks
                 (run-all
                   (map (fn (p) (match p ((Proof lang name _ _) (lean-job (list (proof-path name lang ".lean"))))))
                     ps)))
               (rows (map proof-row (zip ps (zip certs checks)))))
          (map (fn (lang) (unproven lang rows n)) (quote (qc lua js))))))))
(define (checked-files ps n) (-> ((seq Proof) int) (seq Law))
  (let ((built (run-one (lean-job (list "--root=proof" "-o" (%symcat (PROOFS) "Cert.olean") "proof/Cert.lean")))))
    (if (ran? built) (check-certificates ps n) (list (Law (quote jones-extractor) (outcome built))))))
(define (jones-proof) (-> () (seq Law))
  (if (not (host-has? "lean"))
    (list (Law (quote jones-proof) "lean required: install Lean from proof/lean-toolchain on PATH"))
    (jones-proof-run)))
(define (jones-proof-run) (-> () (seq Law))
  (let* ((names (PROVEN-FILES))
         (_ (run-jobs (list (list "mkdir" "-p" (PROOFS)))))
         (rs
           (run-all
             (app (list (lean-job (list "-o" (%symcat (PROOFS) "Jones.olean") "proof/Jones.lean")) (mix-image))
               (app (map (fn (n) (list (qx) (quote show) (quote qc) (%symcat n ".qc"))) names)
                 (app (residual-jobs names (quote lua)) (residual-jobs names (quote js)))))))
         (theory (ran-nth rs 0))
         (n (len names)))
    (cond
      ((not (ran? theory))
       (list
         (Law (quote jones-theory)
           (%symcat "proof/Jones.lean, which needs the Lean of proof/lean-toolchain on PATH: " (outcome theory)))))
      ((not (checked-batch? rs (+ 2 (* 3 n)))) (list (Law (quote jones-inputs) "missing or failed residual inputs")))
      (else
        (let* ((img (image-of (outcome (ran-nth rs 1))))
               (twins (map out-of (take (drop rs 2) n)))
               (terms (map one-in twins))
               (selves (run-all (map (fn (p) (self-job img (%car p) (%cdr p))) (zip names terms))))
               (ps (concat-map proof-files names)))
          (cond
            ((not (checked-batch? selves n)) (list (Law (quote jones-self) "missing or failed self-specializations")))
            ((not (all? (fn (p) (wrote? (proof-path (%car p) (quote twin) ".qc") (%cdr p))) (zip names twins)))
             (list (Law (quote jones-twins) "could not write reference programs")))
            ((not
               (all?
                 (fn (p)
                   (wrote? (proof-path (%car p) (quote qc) ".twin")
                     (%sys-show (list (quote let) (kid (%cdr p) 1) (on-input (%cdr p))))))
                 (zip names terms)))
             (list (Law (quote jones-twins) "could not write QC reference programs")))
            ((not (keep-residuals! names (quote qc) selves)) (list (Law (quote jones-qc) "could not write residuals")))
            ((not (keep-residuals! names (quote lua) (take (drop rs (+ 2 n)) n)))
             (list (Law (quote jones-lua) "could not write residuals")))
            ((not (keep-residuals! names (quote js) (drop rs (+ 2 (* 2 n)))))
             (list (Law (quote jones-js) "could not write residuals")))
            (else (checked-files ps n))))))))
