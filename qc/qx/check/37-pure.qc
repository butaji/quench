(data Runtime
  (Runtime (name sym) (program (seq (or sym int))) (rows (-> (sym) sym)) (facts (-> (sym) (seq sym))) (linked bool)))
(define (small-runtime name interp prog)
  (Runtime name (list "true") (fn (_) (%sys-show (program-in prog)))
    (fn (img)
      (on-image img (%symcat "facts-" name)
        (list (quote bta) (list (quote let) (list (list (quote run) interp)) (quote ((run prog) x))) (quote (prog)))))
    #f))
(define (whole-runtime name) (-> (sym) Runtime)
  (Runtime name (job (quote free) name (SUM-IN name) (quote ())) main-of (fn (_) (facts-job (%symcat "x." name))) #t))
(define (SUM-IN lang) (-> (sym) sym) (%symcat "qc/qx/check/jones/01-sum." lang))
(define (RUNTIMES) (-> () (seq Runtime))
  (list (whole-runtime "lua") (whole-runtime "js") (small-runtime "qc" (EVAL) (FACT))
    (small-runtime "tagged" (TAGGED)
      (quote ((fact (n) (if (%lt n 2) 1 (%mul n (fact (%sub n 1))))) (main (x) (fact x)))))))
(define (runtime-name r) (-> (Runtime) sym) (match r ((Runtime n _ _ _ _) n)))
(data StepStatus (VerifiedStep) (RetainedSyntax (atoms int)) (OpenStep (why sym)))
(define (verified-step? s) (-> (StepStatus) bool) (match s ((VerifiedStep) #t) (else #f)))
(define (step-text s) (-> (StepStatus) sym)
  (match s
    ((VerifiedStep) "pure")
    ((RetainedSyntax n) (cat (list (itos n) " atoms of its own syntax")))
    ((OpenStep why) why)))
(data Steps (Steps (name sym) (p1 StepStatus) (p2 StepStatus) (evidence StepStatus) (wrong (seq sym))))
(define (early-ann ann) (-> (sym) sym) (paren (list (paren (list "ann" ann "syntax")))))
(define (wrong-value name) (list (quote %cons) name (quote x)))
(define (wrong-part name)
  (list (quote %cons) (list (quote %cons) (quote (quote part)) (list (quote %cdr) name)) (quote x)))
(define (wrong-growth name)
  (list (quote let) (quote ((grow (fn (p i) (if (%lt i 0) (%car p) (grow (%cons 1 p) (%sub i 1)))))))
    (list (quote grow) name (quote x))))
(define (wrong-argument name) (list (quote f) name (quote x)))
(define (mix-text-job img name how term rows) (text-job img name (paren (list how (%sys-show term) rows))))
(define (syntax-probes) (-> () (seq (pair sym (-> (sym) Term))))
  (list (%cons "value" wrong-value) (%cons "argument" wrong-argument) (%cons "part" wrong-part)
    (%cons "growth" wrong-growth)))
(define (probe-jobs img n stage source rows) (-> (sym sym sym sym sym) (seq (seq sym)))
  (map (fn (p) (mix-text-job img (cat (list "wrong-" stage "-" (%car p) "-" n)) "mix" ((%cdr p) source) rows))
    (syntax-probes)))
(define (steps-job img maker spec-ann r rows ann) (-> (sym sym sym Runtime sym sym) (seq (seq sym)))
  (let* ((n (runtime-name r)) (early (early-ann ann)) (tree (text-or-empty (kid (kid (read-data rows) 0) 0))))
    (app
      (list (spec-job maker (%symcat "pure-p1-" n) "spec" ann rows)
        (if (linked-runtime? r) (made-compiler-job n) (spec-job maker (%symcat "pure-p2-" n) "spec" spec-ann early)))
      (app (probe-jobs img n "p1" tree rows) (probe-jobs img n "p2" (quote ann) early)))))
(define (source-row? row) (if (exact-fields? row 3) (%eq? (kid row 2) (quote syntax)) #f))
(define (projection-sources xs seen sources)
  (fills seen)
  (cond
    ((%null? xs) sources)
    ((not (pair? xs)) "invalid input list")
    (else
      (let* ((row (%car xs)) (key (kid row 0)) (source (source-row? row)))
        (cond
          ((not (or (sym? key) (int? key))) "invalid input name")
          ((not (or source (exact-fields? row 2))) "invalid input row")
          ((tbl-has? seen key) "duplicate input")
          (else
            (begin
              (tbl-put! seen key #t)
              (projection-sources (%cdr xs) seen (if source (%cons row sources) sources)))))))))
(define (projection-state nodes-of rows o) (-> ((-> (Term (seq sym)) (seq sym)) (-> () sym) sym) StepStatus)
  (let ((s (step-state o)))
    (if (verified-step? s)
      (let* ((forms (%sys-parse (rows)))
             (sources
               (if (exact-fields? forms 1)
                 (projection-sources (kid forms 0) (tbl-new 8) (quote ()))
                 "expected one input list")))
        (cond
          ((sym? sources) (OpenStep sources))
          ((%null? sources) (OpenStep "no syntax input"))
          (else
            (let* ((nodes (fold (fn (r acc) (nodes-of (kid r 1) acc)) (quote ()) sources))
                   (n (syntax-left (kid (read-data o) 1) (tbl-set-of nodes))))
              (if (= n 0) s (RetainedSyntax n))))))
      s)))
(define (step-state o) (-> (sym) StepStatus)
  (cond
    ((if (starts? "(residual " o) (residual-output? o #t) #f) (VerifiedStep))
    ((has-text? "impure" o) (OpenStep (shorten (%slice o (%find o "impure" 0) (%byte-len o)))))
    (else (OpenStep (%symcat "not a verified residual: " (shorten o))))))
(define (require-image name step) (-> (sym sym) sym)
  (cat
    (list name "=$(\"" (qx) "\" show " step " 2>/dev/null) && test -s \"$" name
      "\" || { echo 'missing image from qx show " step "' >&2; exit 2; }; ")))
(define (quench-on runtime rest) (-> (sym sym) sym) (cat (list (starter) " " runtime " " rest " 2>&1")))
(define (load-job lang) (-> (sym) (seq sym))
  (let ((img (cat (list (tmp (%symcat "wrong-step-" lang)) ".img")))
        (runtime (require-image "r" (%symcat "image x." lang))))
    (scratch-job img
      (cat
        (list runtime (require-image "p" (%symcat "p1-image " (SUM-IN lang))) (quench-on "\"$r\"" "\"$p\"")
          " >/dev/null || exit 2; cp \"$p\" " img
          " || exit 2; b=$(od -An -tu1 -j56 -N1 \"$p\") || exit 2; printf \"\\\\$(printf %03o $(((b+1)%256)))\" | dd \
           of="
          img " bs=1 seek=56 conv=notrunc 2>/dev/null || exit 2; " (quench-on "\"$r\"" img))))))
(define (foreign-job name lang other) (-> (sym sym sym) (seq sym))
  (let ((img (cat (list (tmp name) ".img"))))
    (scratch-job img
      (cat
        (list (require-image "r" (%symcat "image x." lang)) (require-image "u" (%symcat "units x." other))
          "cat \"$r\" \"$u\" > " img " || exit 2; " (quench-on img (%symcat "qc/qx/check/hot/step." lang)))))))
(data KeyProbe (KeyProbe (label sym probe-name) (job (seq sym) probe-job)))
(define (key-probes ns) (-> ((seq sym)) (seq KeyProbe))
  (app (map (fn (n) (KeyProbe (%symcat "wrong-step-" n) (load-job n))) ns)
    (concat-map
      (fn (n)
        (map
          (fn (other)
            (let ((name (cat (list "wrong-compiler-" n "-with-" other)))) (KeyProbe name (foreign-job name n other))))
          (keep (fn (other) (not (%eq? n other))) ns)))
      ns)))
(define (link-error) (-> () sym) "error: the program was linked to another runtime")
(define (link-rejected? r) (-> (Ran) truth)
  (and (%eq (status-of r) 1) (%eq? (out-of r) (link-error)) (%eq? (err-of r) "")))
(define (key-laws probes outs) (-> ((seq KeyProbe) (seq Ran)) (seq Law))
  (map
    (fn (p)
      (let ((r (%cdr p)))
        (Law (probe-name (%car p))
          (if (link-rejected? r)
            #t
            (cat (list "expected runtime rejection, exit " (status-of r) " " (shorten (outcome r))))))))
    (zip probes outs)))
(define (key-contracts) (-> () (seq Law))
  (let ((rejects (fn (status msg) (link-rejected? (Ran status 0 msg "" 0))))
        (names (map probe-name (key-probes (quote (a b c))))))
    (list
      (Law (quote link-status)
        (if
          (and (rejects 1 (link-error)) (not (rejects 0 (link-error))) (not (rejects 2 (link-error)))
            (not (rejects -1 (link-error))) (not (rejects 1 (%symcat "extra " (link-error)))))
          #t
          "invalid runtime rejection"))
      (Law (quote link-pairs)
        (if
          (same-data? names
            (quote (wrong-step-a wrong-step-b wrong-step-c wrong-compiler-a-with-b wrong-compiler-a-with-c
                     wrong-compiler-b-with-a wrong-compiler-b-with-c wrong-compiler-c-with-a wrong-compiler-c-with-b)))
          #t
          "incorrect runtime pairs")))))
(define (linked-runtime? r) (-> (Runtime) bool) (match r ((Runtime _ _ _ _ linked) linked)))
(define (linked-names) (-> () (seq sym)) (map runtime-name (keep linked-runtime? (RUNTIMES))))
(define (stage-type-laws) (-> () (seq Law))
  (let* ((ns (linked-names)) (rs (run-all (map (fn (n) (language-job (quote stage-types) n)) ns))))
    (map
      (fn (p)
        (let ((n (%car p)) (r (%cdr p)))
          (Law (%symcat "staged-types-" n)
            (cond
              ((not (ran? r)) (shorten (err-of r)))
              ((%eq? (out-of r) "verified") #t)
              (else "missing stage type verification")))))
      (zip ns rs))))
(define (SHARED) (-> () (seq sym))
  (app (FILES (quote agree))
    (list "qc/kernel/hot.qc" "qc/kernel/print.qc" "qc/qx/program.qc" "qc/qx/linked.qc" "qc/qx/link.qc")))
(define (names-a-runtime? t n)
  (cond
    ((pair? t) (any? (fn (e) (names-a-runtime? e n)) (all-kids t)))
    ((sym? t) (let ((x (text-or-empty t))) (if (%eq? x n) #t (starts? (%symcat n "-") x))))
    (else #f)))
(define (runtime-mentions f) (-> (sym) (seq sym))
  (let* ((source (%sys-read f)) (forms (if (sym? source) (%sys-parse source) (quote ()))))
    (if (pair? forms)
      (map (fn (n) (cat (list n " in " f " "))) (keep (fn (n) (names-a-runtime? forms n)) (list "lua" "js" "tagged")))
      (list (%symcat "missing shared forms in " f)))))
(define (nameless-law) (-> () Law)
  (let ((bad (concat-map runtime-mentions (SHARED))))
    (Law (quote pure-names-no-runtime)
      (cond
        ((not
           (all? (fn (e) (names-a-runtime? e "js"))
             (all-kids (quote ((js x) (f js) (quote js) (js-get x) (let ((js 1)) x))))))
         "missed runtime reference")
        ((names-a-runtime? (quote (json js2 (x-js y))) "js") "unrelated name rejected")
        ((%null? bad) #t)
        (else (cat bad))))))
(define (checked-state file) (-> (sym) StepStatus)
  (let* ((r (run-one (list (qx) (quote show) (quote jones-detail) file))) (_ (remove-file file)))
    (detail-state (if (ran? r) (read-data (paren (list (out-of r)))) (quote ())))))
(define (detail-state forms)
  (let* ((row (kid forms 0)) (places (kid row 1)) (report (report-in (list (kid row 0)))))
    (match (report-cost report)
      ((JonesCost _ n _ _)
       (cond
         ((not
            (and (exact-fields? forms 1) (exact-fields? row 2) (not (< n 0)) (exact-fields? places n)
              (all? sym? (all-kids places))))
          (OpenStep "missing or invalid Jones detail"))
         ((= n 0) (evidence-state report))
         (else
           (OpenStep (cat (list (step-text (evidence-state report)) ", first: " (text-or-empty (kid places 0)))))))))))
(define (evidence-state report) (-> (JonesReport) StepStatus)
  (match report
    ((JonesReport cost n)
     (let ((v (raw-verdict cost)))
       (cond
         ((< n 0) (OpenStep "missing or invalid Jones evidence"))
         ((< 0 n)
          (OpenStep (cat (list (if (%eq? v #t) "" (%symcat (text-or-empty v) ", ")) n " operations without evidence"))))
         ((%eq? v #t) (VerifiedStep))
         (else (OpenStep (text-or-empty v))))))))
(define (checked-function name args out) (-> (sym (seq sym) sym) StepStatus)
  (checked-state (written name (%sys-show (list (quote fn) args (kid (read-data out) 1))))))
(define (compiler-state name ann out) (-> (sym sym sym) StepStatus)
  (let ((s (projection-state plan-nodes-in (fn () (early-ann ann)) out)))
    (if (verified-step? s) (checked-function name (quote (clean-up svals)) out) s)))
(define (p1-evidence r out) (-> (Runtime sym) StepStatus)
  (match r
    ((Runtime n _ _ _ linked)
     (if linked
       (linked-evidence (run-one (list (qx) (quote show) (quote jones-residual) (SUM-IN n))) (kid (read-data out) 1))
       (checked-function (%symcat "pure-target-" n) (quote (x)) out)))))
(define (linked-evidence got expected)
  (let* ((forms (if (ran? got) (%sys-parse (out-of got)) (quote ()))) (row (kid forms 0)))
    (cond
      ((not (and (exact-fields? forms 1) (exact-fields? row 2))) (OpenStep "missing or invalid linked result"))
      ((not (same-data? (kid row 0) expected)) (OpenStep "generated target differs from direct P1"))
      (else (evidence-state (report-in (kids-from row 1)))))))
(define (reproduces name compiler inputs expected) (-> (sym sym sym sym) StepStatus)
  (reproduction-state name (run-one (compiled-by name compiler inputs)) expected))
(define (reproduction-state name got expected) (-> (sym Ran sym) StepStatus)
  (cond
    ((not (ran? got)) (OpenStep (%symcat name " failed to execute")))
    ((%eq? (same-term name (out-of got) expected) #t) (VerifiedStep))
    (else (OpenStep (%symcat name " differs from direct specialization")))))
(data CheckedOutput (CheckedTerm (term sym)) (NoTerm (why sym)))
(define (verified-output out status) (-> (sym StepStatus) CheckedOutput)
  (if (verified-step? status) (CheckedTerm out) (NoTerm (step-text status))))
(define (checked-output out syntax evidence) (-> (sym StepStatus StepStatus) CheckedOutput)
  (verified-output out (if (verified-step? syntax) evidence syntax)))
(define (reproduced-by name compiler inputs target) (-> (sym CheckedOutput sym CheckedOutput) StepStatus)
  (match compiler
    ((NoTerm why) (OpenStep why))
    ((CheckedTerm code)
     (match target
       ((NoTerm why) (OpenStep (%symcat "unverified target: " why)))
       ((CheckedTerm term) (reproduces name code inputs term))))))
(define (self-applied cogen ann) (-> (sym sym) StepStatus)
  (let ((checked (compiler-state "pure-cogen" ann cogen)))
    (if (verified-step? checked) (reproduces "pure-self" cogen (early-ann ann) cogen) checked)))
(define (steps-of r rows ann out cogen) (-> (Runtime sym sym (seq sym) CheckedOutput) (seq Law))
  (let* ((n (runtime-name r))
         (first (text-nth out 0))
         (p1 (projection-state nodes-in (fn () rows) first))
         (evidence (if (verified-step? p1) (p1-evidence r first) (OpenStep "missing pure P1")))
         (compiler (if (linked-runtime? r) (facts-text (text-nth out 1)) (text-nth out 1)))
         (checked (compiler-state (%symcat "pure-compiler-" n) ann compiler))
         (p2
           (reproduced-by (%symcat "pure-compiled-" n) (verified-output compiler checked) rows
             (checked-output first p1 evidence)))
         (p3 (reproduced-by (%symcat "pure-produced-" n) cogen (early-ann ann) (verified-output compiler p2))))
    (runtime-laws (Steps n p1 p2 evidence (drop out 2)) p3)))
(define (contract-verdict expected report)
  (match (report-cost report)
    ((JonesCost syntax places _ _)
     (cond
       ((or (< (report-unexplained report) 0) (bad-cost? (report-cost report))) "missing or invalid Jones evidence")
       ((not (= syntax 0)) (raw-verdict (report-cost report)))
       ((case expected ((right) (= places 0)) ((wrong) (< 0 places)) (else #f)) #t)
       (else (cat (list places " places without a proven type")))))))
(define (forwarded-write-law name call expected)
  (write-law name
    (list (quote fn) (quote (x))
      (list (quote let)
        (quote ((f_1 (fn (dst :int%1) (%store dst :int%1 7))) (f_2 (fn (p q) (f_1 p 0))) (f_3 (fn (a b) (f_2 b a)))))
        (list (quote let) (quote ((b (%alloc 1)))) call)))
    expected))
(define (tag-choice-law tag expected) (-> (sym (seq sym)) Law)
  (let ((f (quote (fn (p) (if (if (%eq? (%car p) (quote a)) 1 (%eq? (%car p) (quote b))) (%add (%cdr p) 1) 0)))))
    (places-law (%symcat "tag-choice-" tag)
      (list (quote fn) (quote ())
        (list (quote let) (list (list (quote f_1) f))
          (list (quote f_1) (list (quote %cons) (list (quote quote) tag) (quote (quote wrong))))))
      expected)))
(define (loop-maker-law name exit expected)
  (let* ((step (quote (let ((_ (%store b i v))) (go (%add i 1)))))
         (go (list (quote fn) (quote (i)) (list (quote if) (quote (%lt i n)) step exit)))
         (body (list (quote let) (list (list (quote go) go)) (quote (go 0))))
         (make (list (quote fn) (quote (n v)) (list (quote let) (quote ((b (%alloc n)))) body))))
    (places-law name
      (list (quote fn) (quote ()) (list (quote let) (list (list (quote make) make)) (quote (%load (make 4 1) 3))))
      expected)))
(define (map-slot-law name index expected)
  (-> (sym (or int (pair (lits %shl) (pair int (pair int nil)))) (seq sym)) Law)
  (let* ((read (list (quote %slot) (quote :shapemap%1) index))
         (probe (list (quote if) (quote (%eq? (%kind :shapemap%1) (quote ptr))) read (quote (quote ()))))
         (f (list (quote fn) (quote (:shapemap%1)) probe)))
    (places-law name (list (quote fn) (quote (x)) (list (quote let) (list (list (quote f) f)) (quote (f x))))
      expected)))
(define (pair-read-law name pair expected)
  (places-law name
    (list (quote fn) (quote ())
      (list (quote let) (quote ((f (fn (x) (%add (%add (%car x) (%car x)) (%byte-len (%cdr x)))))))
        (list (quote f) pair)))
    expected))
(define (forwarded-scalar-law name use expected)
  (places-law name
    (list (quote fn) (quote ())
      (list (quote let) (quote ((f_0 (fn (:int%1) :int%1)) (f_1 (fn (a) (f_0 a))) (f_2 (fn (b) (f_1 b))))) use))
    expected))
(define (repeated-field-law name yes last expected)
  (let ((tests
          (map
            (fn (i)
              (list (quote if) (list (quote %eq?) (quote (%car (%cdr x))) (list (quote quote) (%symcat "k" (itos i))))
                yes 0))
            (range 0 1600))))
    (places-law name (list (quote fn) (quote (x)) (%cons (quote begin) (app tests (list last)))) expected)))
(define (contract-laws) (-> () (seq Law))
  (app
    (list (repeated-field-law (quote shared-projection) 1 0 (quote ()))
      (repeated-field-law (quote shared-projection-wrong) (quote (%symbyte (%car (%cdr x)) 0))
        (quote (%add (quote bad) 1)) (quote ("(%add 0)" "(quote bad)")))
      (places-law (quote constant-arms-wrong-test) (quote (fn (x) (if (%lt (quote bad) 1) 0 1)))
        (quote ("(%lt 0)" "(quote bad)" "(kinds 1)")))
      (places-law (quote constant-arms-told) (quote (fn (x) (let ((k (quote x))) (if (%eq? k (quote x)) 1 0))))
        (quote ("(told 0)" "(quote always)")))
      (places-law (quote lifted-dead-arm) (quote (fn (x) (%add (if (%lift 0) (quote bad) 1) 1))) (quote ()))
      (forwarded-scalar-law (quote forwarded-result) (quote (%add (f_2 7) 1)) (quote ()))
      (forwarded-scalar-law (quote forwarded-wrong-result) (quote (%symbyte (f_2 7) 0))
        (quote ("(kinds 1)" "(kinds 4)")))
      (forwarded-scalar-law (quote forwarded-wrong-input) (quote (f_2 (quote bad))) (quote ("(quote bad)" "(kinds 1)")))
      (places-law (quote stated-data-symbol)
        (quote (fn () (let ((f (fn (:sym%1) (%symbyte :sym%1 0)))) (f (quote abc))))) (quote ()))
      (places-law (quote stated-data-int) (quote (fn () (let ((f (fn (:sym%1) (%symbyte :sym%1 0)))) (f 7))))
        (quote ("(call 0)" "(quote 7)" "(kinds 4)")))
      (places-law (quote captured-symbol) (quote (fn (x) (let ((f (fn (:sym%1) (%cons :sym%1 x)))) (f (quote a)))))
        (quote ()))
      (places-law (quote captured-int) (quote (fn (x) (let ((f (fn (:sym%1) (%cons :sym%1 x)))) (f 7))))
        (quote ("(call 0)" "(quote 7)" "(kinds 4)")))
      (places-law (quote captured-result)
        (quote (fn (x) (let ((:int%f (fn (:sym%1) (%cons :sym%1 x)))) (:int%f (quote a)))))
        (quote ("(result 0)" "(kinds 1)" ":int%f")))
      (places-law (quote captured-shadow)
        (quote (fn (x)
                 (let ((f (fn (:sym%1) (%cons :sym%1 x))))
                   (%cons (f (quote ok)) (let ((f (fn (:int%2) (%cons :int%2 x)))) (f 3))))))
        (quote ()))
      (loop-maker-law (quote sized-maker-fits) (quote b) (quote ()))
      (loop-maker-law (quote sized-maker-shadow) (quote (let ((b (%alloc 1))) b)) (quote ("(%load 0)" "(word 3)")))
      (places-law (quote sized-maker-outside)
        (quote (fn () (let ((make (fn (n v) (let ((b (%alloc n))) b)))) (%load (make 4 1) 4))))
        (quote ("(%load 0)" "(word 4)")))
      (places-law (quote sized-maker-other)
        (quote (fn () (let ((make (fn (n v) (let ((b (%alloc v))) b)))) (%load (make 4 1) 3))))
        (quote ("(%load 0)" "(word 3)")))
      (map-slot-law (quote shapemap-last) (%sub MAP-WAYS 1) (quote ()))
      (map-slot-law (quote shapemap-outside) MAP-WAYS (list "(%load 0)" (%sys-show (list (quote word) MAP-WAYS))))
      (map-slot-law (quote shapemap-shift) (list (quote %shl) 1 MAP-BITS)
        (list "(%load 0)" (%sys-show (list (quote word) MAP-WAYS))))
      (tag-choice-law (quote a) (quote ("(call 0)" "(quote wrong)" "(kinds 1)")))
      (tag-choice-law (quote b) (quote ("(call 0)" "(quote wrong)" "(kinds 1)"))) (tag-choice-law (quote c) (quote ()))
      (pair-read-law (quote repeated-head) (quote (%cons 7 (quote abc))) (quote ()))
      (pair-read-law (quote repeated-head-wrong) (quote (%cons (quote bad) (quote abc)))
        (quote ("(quote bad)" "(kinds 1)")))
      (pair-read-law (quote distinct-tail) (quote (%cons 7 42)) (quote ("(quote 42)" "(kinds 4)")))
      (forwarded-write-law (quote writes-forwarded-input) (quote (f_3 b x)) "(given main.x)")
      (forwarded-write-law (quote writes-forwarded-local) (quote (f_3 x b)) (quote ()))
      (write-law (quote writes-through-constructed-head) (quote (fn (x) (let ((p (%cons x 0))) (%store (%car p) 0 7))))
        "(given main.x)")
      (write-law (quote writes-through-tail-head)
        (quote (fn (x) (let ((f_1 (fn (:vals%1) (%store (%car (%cdr :vals%1)) 0 7)))) (f_1 x)))) "(given f_1.:vals%1)")
      (write-law (quote writes-pair-head)
        (quote (fn (x) (let ((f_1 (fn (:unitparts%1 :int%2) (%store (%car :unitparts%1) :int%2 7)))) (f_1 x 0))))
        "(given f_1.:unitparts%1)")
      (write-law (quote writes-pair-tail)
        (quote (fn (x)
                 (let
                   ((f_1
                      (fn (:unitparts%1 :int%2)
                        (%store (%cdr :unitparts%1) :int%2 (%load (%cdr :unitparts%1) :int%2)))))
                   (f_1 x 0))))
        "(given f_1.:unitparts%1)"))
    (map
      (fn (c)
        (let* ((n (name-in c)) (report (checked-report (written n (%sys-show (kid c 2))))))
          (Law n (contract-verdict (kid c 1) report))))
      (all-kids
        (quote ((needs-a-list right
                  (fn (x)
                    (let
                      ((f_1 (fn (:vals%1) (%car (%car :vals%1))))
                       (f_2 (fn (:vals%2) (if (%null? :vals%2) 0 (f_1 :vals%2)))))
                      (f_2 x))))
                (needs-a-list-gets-any wrong
                  (fn (x)
                    (let ((f_1 (fn (:vals%1) (%car (%car :vals%1)))) (f_2 (fn (:vals%2 v%3) (if v%3 (f_1 :vals%2) 0))))
                      (f_2 x 1))))
                (needs-on-one-path wrong
                  (fn (:vals%9)
                    (let ((f_1 (fn (:vals%1 v%2) (if v%2 (%car (%car :vals%1)) (%car (%car (%cdr :vals%1)))))))
                      (if (%null? :vals%9) 0 (f_1 :vals%9 0)))))
                (writes-its-own right
                  (fn (x)
                    (let ((f_1 (fn (v%1 v%2 :int%5) (%store v%1 :int%5 v%2))))
                      (let ((v%3 (%alloc 2))) (let ((v%4 (f_1 v%3 x 0))) (%load v%3 0))))))
                (writes-the-input wrong
                  (fn (x) (let ((f_1 (fn (v%1 v%2 :int%5) (%store v%1 :int%5 v%2)))) (f_1 x 7 0))))
                (reads-pair-fields right
                  (fn (x)
                    (let ((f_1 (fn (:unitparts%1) (%add (%len (%car :unitparts%1)) (%len (%cdr :unitparts%1))))))
                      (f_1 x))))
                (writes-a-field wrong
                  (fn (:sxb%9)
                    (let ((f_1 (fn (v%1 v%2 :int%5) (%store v%1 :int%5 v%2)))) (f_1 (%load :sxb%9 3) 7 0))))))))))
(define (linked-evidence-law) (-> () Law)
  (Law (quote projection-linked-evidence)
    (let ((accepts (fn (r) (verified-step? (linked-evidence r (quote (x)))))))
      (if
        (and (accepts (Ran 0 0 "((x) ((0 0 1 0) 0))" "" 0)) (not (accepts (Ran 1 0 "((x) ((0 0 1 0) 0))" "" 0)))
          (not
            (any? (fn (s) (accepts (Ran 0 0 s "" 0)))
              (list "((y) ((0 0 1 0) 0))" "((x) ((0 0 1 0) 1))" "((x))" "((x) ())" "((x) ((0 0 1 0) 0) extra)"
                "((x) ((0 0 1 0) 0)) extra"))))
        #t
        "linked evidence accepted a different, incomplete or unverified target"))))
(define (detail-law) (-> () Law)
  (Law (quote projection-detail)
    (if
      (and (verified-step? (detail-state (quote ((((0 0 7 2) 0) ())))))
        (not (verified-step? (detail-state (quote ((((0 0 7 2) 0) (extra)))))))
        (not (verified-step? (detail-state (quote ((((0 0 7 2) 0) ()) extra)))))
        (%eq? (step-text (detail-state (quote ((((0 1 7 2) 3) (fault))))))
          "residual syntax 0 untyped 1, 3 operations without evidence, first: fault"))
      #t
      "lost a type fault or accepted mismatched evidence")))
(define (chain-laws) (-> () (seq Law))
  (let* ((yes (VerifiedStep))
         (open (OpenStep "missing evidence"))
         (left (RetainedSyntax 1))
         (blocked
           (fn (name a b)
             (Law name (if (verified-step? (reproduced-by name a "()" b)) "accepted incomplete projection" #t))))
         (compiler "(residual (quote (residual 42 () ())) () ())")
         (code (verified-output compiler yes))
         (target "(residual 42 () ())"))
    (list (linked-evidence-law) (detail-law)
      (Law (quote projection-whole-report)
        (if
          (all?
            (fn (s)
              (let ((r (report-of (Ran 0 0 s "" 0))))
                (and (< (report-unexplained r) 0) (not (%eq? (contract-verdict (quote right) r) #t))
                  (not (%eq? (contract-verdict (quote wrong) r) #t)) (not (verified-step? (evidence-state r))))))
            (list "((0 0) 0)" "((0 1 0) 0)" "((0 0 -1 0) 0)" "((0 1 0 bad) 0)" "((0 0 0 0) 0) extra"))
          #t
          "accepted partial Jones report"))
      (Law (quote projection-contract-syntax)
        (if
          (or (%eq? (contract-verdict (quote right) (JonesReport (JonesCost 1 0 4 0) 0)) #t)
            (%eq? (contract-verdict (quote wrong) (JonesReport (JonesCost 1 1 4 0) 0)) #t))
          "accepted a contract report with residual syntax"
          #t))
      (Law (quote projection-both-causes)
        (if
          (%eq? (step-text (evidence-state (report-of (Ran 0 0 "((0 1 7 2) 3)" "" 0))))
            "residual syntax 0 untyped 1, 3 operations without evidence")
          #t
          "lost a projection failure"))
      (blocked "missing-target-evidence" code (checked-output target yes open))
      (blocked "impure-target" code (checked-output target left yes))
      (blocked "missing-compiler-evidence" (checked-output compiler yes open) (verified-output target yes))
      (blocked "failed-reproduction" code (verified-output target (OpenStep "different output"))))))
(define (reproduction-laws) (-> () (seq Law))
  (let* ((name "same-target")
         (got (run-one (compiled-by name "(residual (quote (residual 42 () ())) () ())" "()")))
         (same (reproduction-state name got "(residual 42 () ())")))
    (list (Law (quote exact-projection) (if (verified-step? same) #t (step-text same)))
      (Law (quote different-projection)
        (cond
          ((not (verified-step? same)) "missing verified reference")
          ((verified-step? (reproduction-state name got "(residual 43 () ())")) "accepted different target")
          (else #t))))))
(define (WRONGS) (-> () (seq sym))
  (concat-map (fn (stage) (map (fn (p) (%symcat stage (%car p))) (syntax-probes))) (list "p1-" "p2-")))
(define (syntax-error? o) (-> (sym) truth)
  (if (starts? "(refused " o)
    (let* ((forms (read-data (cat (list "(" o ")")))) (r (kid forms 0)))
      (cond
        ((not (exact-fields? forms 1)) #f)
        ((not (exact-fields? r 2)) #f)
        ((not (head-is? r (quote refused))) #f)
        (else (starts? "impure:" (text-or-empty (kid r 1))))))
    #f))
(define (refused-syntax what o) (-> (sym sym) Law)
  (Law what (if (syntax-error? o) #t (%symcat "expected syntax rejection, got " (shorten o)))))
(define (wrong-laws n outs) (-> (sym (seq sym)) (seq Law))
  (map (fn (p) (refused-syntax (cat (list "wrong-" (%car p) "-" n)) (%cdr p))) (zip (WRONGS) outs)))
(define (step-cells s p3) (-> (Steps StepStatus) (seq (pair sym StepStatus)))
  (match s
    ((Steps _ p1 p2 evidence _)
     (list (%cons "P1" p1) (%cons "P2" p2) (%cons "P3" p3) (%cons "typed Jones P1" evidence)))))
(define (closed-law name n) (-> (sym int) Law)
  (Law name (if (= n 0) #t (cat (list (itos n) " unverified, expected zero")))))
(define (runtime-laws s p3) (-> (Steps StepStatus) (seq Law))
  (match s
    ((Steps n _ _ _ wrong)
     (let ((cells (step-cells s p3)))
       (begin
         (each (fn (c) (say (list "cell " n " " (%car c) ": " (step-text (%cdr c))))) cells)
         (%cons (closed-law (%symcat "open-" n) (len (keep (fn (c) (not (verified-step? (%cdr c)))) cells)))
           (wrong-laws n wrong)))))))
(define (unproved-in t)
  (cond
    ((not (pair? t)) 0)
    ((head-is? t (quote quote)) 0)
    ((head-is? t (quote Unproved)) 1)
    (else (fold (fn (e n) (+ n (unproved-in e))) 0 (all-kids t)))))
(define (in-groups xs n) (-> ((seq sym) int) (seq (seq sym)))
  (if (pair? xs) (%cons (take xs n) (in-groups (drop xs n) n)) (quote ())))
(define (release-laws) (-> () (seq Law))
  (let* ((ns (linked-names))
         (paths (map (fn (lang) (written (%symcat "refuse-unproved-" lang) "unchanged")) ns))
         (rs (run-all (map (fn (p) (list (qx) "build" (%cdr p) (%car p))) (zip ns paths)))))
    (map
      (fn (p)
        (let* ((lang (%car (%car p))) (path (%cdr (%car p))) (r (%cdr p)) (after (%sys-read path)))
          (Law (%symcat "refuse-unproved-" lang)
            (cond
              ((not (= (status-of r) 1)) "expected release refusal")
              ((not (has-text? (%symcat "unproved compiler for " lang) (err-of r))) (shorten (err-of r)))
              ((not (%eq? after "unchanged")) "refused build replaced output")
              (else #t)))))
      (zip (zip ns paths) rs))))
(define (unproved-law) (-> () Law)
  (let* ((source (%sys-read "qc/qx/link.qc")) (forms (if (sym? source) (%sys-parse source) (quote ()))))
    (if (pair? forms)
      (closed-law (quote open-linked) (unproved-in forms))
      (Law (quote open-linked) "missing link implementation"))))
(define (pin-laws maker) (-> (sym) (seq Law))
  (let* ((cases
           (quote ((pair-pin (k (%cons (quote a) 0)) (residual 42 () ()))
                   (record-pin (k (%rec 1 (quote (x)) (quote name))) (residual 42 () ()))
                   (pin-not-a-constant (%cons (quote a) 0) (refused invalid-pin))
                   (pin-extra-constant (k (%cons (quote a) 0) 0) (refused invalid-pin))
                   (pin-extra-quote (k (%cons (quote a b) 0)) (refused invalid-pin))
                   (pin-extra-field (k (%cons (quote a) 0 extra)) (refused invalid-pin))
                   (pin-free-name (k (%cons x 0)) (refused nonliteral-pin))
                   (pin-missing-field (k (%rec 1 (quote (x)))) (refused invalid-pin)))))
         (rows
           (map
             (fn (c)
               (list (name-in c)
                 (cat (list "((k 42) (-1 () (k 0) () () 0 0 0 0) () 1 ((" (%sys-show (kid c 1)) " key)) () ())"))
                 (kid c 2)))
             (all-kids cases))))
    (projection-examples maker rows "()")))
(define (projection-examples maker rows inputs) (-> (sym (seq Term) sym) (seq Law))
  (let ((reverse-rows (map (fn (r) (list (%symcat "reversed-" (name-in r)) (kid r 1) (kid r 2))) rows)))
    (app (maker-examples maker "spec-given" rows inputs) (maker-examples maker "reversed-given" reverse-rows inputs))))
(define (maker-examples maker how rows inputs) (-> (sym sym (seq Term) sym) (seq Law))
  (let ((outs (projection-jobs (map (fn (c) (spec-job maker (name-in c) how (text-or-empty (kid c 1)) inputs)) rows))))
    (map
      (fn (p)
        (let* ((c (%car p)) (n (name-in c)) (out (%cdr p)))
          (Law n (if (same-data? (read-data (cat (list "(" out ")"))) (list (kid c 2))) #t (shorten out)))))
      (zip rows outs))))
(define (binding-laws maker) (-> (sym) (seq Law))
  (let ((scope (fn (bs) (cat (list "((let " bs " (k 8) ()) (-1 () (k 0) () () 0 0 0 0) () 0 () () ())"))))
        (bad (quote (refused invalid-binding))))
    (projection-examples maker
      (list (list "bindings-valid" (scope "((1 (k 11)) (2 (k 22)))") (quote (residual 8 () ())))
        (list "bindings-duplicate" (scope "((1 (k 11)) (1 (k 22)))") (quote (refused duplicate-entry-id)))
        (list "bindings-dotted" (scope "((1 (k 11)) . tail)") (quote (refused invalid-bindings)))
        (list "binding-bad-id" (scope "((x (k 11)))") bad) (list "binding-extra-field" (scope "((1 (k 11) extra))") bad)
        (list "binding-missing-value" (scope "((1))") bad) (list "binding-bad-term" (scope "((1 42))") bad))
      "()")))
(define (top-cell-laws maker) (-> (sym) (seq Law))
  (let ((scope
          (fn (ids)
            (cat
              (list "((let ((1 (k 11)) (2 (k 22)) (3 (k 33))) (v 3) " ids
                ") (-1 () (k 0) () () 0 0 0 0) ((9 outer 0)) 0 () () ())"))))
        (missing (quote (refused missing-top-cell))))
    (projection-examples maker
      (list (list "top-subset" (scope "(1 3)") (quote (residual 33 () ()))) (list "top-missing" (scope "(4)") missing)
        (list "top-outside-scope" (scope "(9)") missing) (list "top-repeated" (scope "(1 1)") missing)
        (list "top-out-of-order" (scope "(3 1)") missing)
        (list "top-dotted" (scope "(1 . 2)") (quote (refused invalid-top-list))))
      "()")))
(define (operand-laws maker) (-> (sym) (seq Law))
  (let ((probe (fn (term) (cat (list "(" term " (-1 () (k 0) () () 0 0 0 0) () 0 () () ())"))))
        (arity (quote (refused call-arity))))
    (projection-examples maker
      (list (list "static-short" (probe "(sop %add ((k 1)))") arity)
        (list "static-long" (probe "(sop %cons ((k 7) (k 1) (k 2)))") arity)
        (list "dynamic-short" (probe "(dop %add ((k 1)))") arity)
        (list "arity-before-evaluation" (probe "(dop %add ((v 777)))") arity)
        (list "dynamic-long" (probe "(dop %store ((k 0) (k 1) (k 2) (k 3)))") arity)
        (list "improper-operands" (probe "(dop %car ((k 1) . bad))") arity)
        (list "zero-operand-effect" (probe "(dop %clock ())") (quote (residual (%clock) () ())))
        (list "named-allocation" (probe "(alloc unit ((k 2)))") (quote (residual (%alloc 2) () ())))
        (list "allocation-before-evaluation" (probe "(alloc unit ((v 99) (k 3)))") arity)
        (list "improper-allocation" (probe "(alloc unit ((k 1) . tail))") arity)
        (list "improper-before-unknown" (probe "(sop %bogus ((k 1) . tail))") arity)
        (list "allocation-short" (probe "(alloc 0 ())") arity)
        (list "record-short" (probe "(sop %rec ((k 2) (k ())))") arity)
        (list "unknown-operation" (probe "(sop %bogus ((k 1)))") (quote (refused (unknown-operation %bogus))))
        (list "fault-load-operands" (probe "(sop %load ((k 2) (k 7)))") (quote (residual ((quote %load) 2 7) () ())))
        (list "fault-store-operands" (probe "(sop %store ((k 2) (k 7) (k 9)))") (quote (residual (%store 2 7 9) () ())))
        (list "call-unary-short" "((dcall (v 1) ()) (-1 () (k 0) () () 0 0 0 0) ((1 %car 0)) 0 () () ())" arity)
        (list "call-binary-short" "((dcall (v 1) ((k 1))) (-1 () (k 0) () () 0 0 0 0) ((1 %cons 0)) 0 () () ())" arity)
        (list "call-ternary-long"
          "((dcall (v 1) ((k 1) (k 2) (k 3) (k 4))) (-1 () (k 0) () () 0 0 0 0) ((1 %store 0)) 0 () () ())" arity))
      "()")))
(define (entry-laws maker) (-> (sym) (seq Law))
  (let* ((leaf "(5 () (k 42) () () foo 1 0 0)")
         (fork "( (4 () (k 11) () () bar 1 0 0) 5 () (k 42) () () foo 1 0 0)")
         (modes
           (fn (op ids pd)
             (cat (list "((" op " (lam 5) ((5 5)) ()) (5 " ids " (k 42) () " pd " foo 1 0 1) () 0 () () ())"))))
         (captures
           (fn (op ids)
             (cat
               (list "((let ((17 (k 42))) (" op " (lam 5 17) ((5 4)) ()) ()) ((4 () (v 17) " ids
                 " () bar 1 0 0) 5 () (k 11) (17) () foo 1 0 0) () 0 () () ())"))))
         (redirect
           (fn (op)
             (cat
               (list "((" op
                 " (lam 5) ((5 4)) ()) ((4 () (k 42) () () bar 1 0 0) 5 (7) (k 11) () (0) foo 1 0 1) () 0 () () ())"))))
         (arity
           (fn (op args)
             (cat (list "((" op " (lam 5) ((5 5)) " args ") (5 (7) (k 42) () (0) foo 1 0 1) () 0 () () ())"))))
         (captured-call
           (fn (args)
             (cat
               (list "((let ((17 (k 99))) (mcall (lam 5 17) ((5 5)) " args
                 ") ()) (5 (7) (v 7) (17) (0) () 0 0 0) () 0 () () ())"))))
         (dispatch (fn (op choices) (cat (list "((" op " (lam 5) " choices " ()) " fork " () 0 () () ())"))))
         (local (fn (term) (cat (list "(" term " (5 () (k 42) () () () 0 0 0) () 0 () () ())"))))
         (lookup (fn (id tree) (cat (list "((sop %kind ((lam " id "))) " tree " () 0 () () ())")))))
    (projection-examples maker
      (list (list "selected-body" (dispatch "ucall" "((4 5) (5 4))") (quote (residual 11 () ())))
        (list "same-closure"
          "((sop %eq? ((let ((17 (k 42))) (lam 5 17) ()) (let ((17 (k 42))) (lam 5 17) ()))) (5 () (v 17) (17) () () 0 \
           0 0) () 0 () () ())"
          (quote (residual 1 () ())))
        (list "different-closure"
          "((sop %eq? ((let ((17 (k 42))) (lam 5 17) ()) (let ((17 (k 43))) (lam 5 17) ()))) (5 () (v 17) (17) () () 0 \
           0 0) () 0 () () ())"
          (quote (residual 0 () ())))
        (list "selected-owner" (dispatch "mcall" "((5 4))") (quote (residual (foo) () ())))
        (list "selected-self" (dispatch "mcall" "((5 5))") (quote (residual (foo) () ())))
        (list "missing-mode" (modes "mcall" "(7)" "()") (quote (refused parameter-modes)))
        (list "invalid-mode" (modes "ucall" "(7)" "(3)") (quote (refused parameter-modes)))
        (list "negative-mode" (modes "mcall" "(7)" "(-1)") (quote (refused parameter-modes)))
        (list "extra-mode" (modes "ucall" "()" "(0)") (quote (refused parameter-modes)))
        (list "redirect-ucall" (redirect "ucall") (quote (refused candidate-arity)))
        (list "redirect-mcall" (redirect "mcall") (quote (refused candidate-arity)))
        (list "captured-order"
          "((let ((17 (k 47)) (18 (k 5))) (ucall (lam 5 17 18) ((5 4)) ()) ()) ((4 () (sop %sub ((v 17) (v 18))) (17 \
           18) () bar 1 0 0) 5 () (k 11) (17 18) () foo 1 0 0) () 0 () () ())"
          (quote (residual 42 () ())))
        (list "captured-ucall" (captures "ucall" "(17)") (quote (residual 42 () ())))
        (list "captured-mcall" (captures "mcall" "(17)") (quote (residual (foo) () ())))
        (list "redirect-layout"
          "((let ((17 (k 47)) (18 (k 5))) (mcall (lam 5 18 17) ((5 4)) ()) ()) ((4 () (sop %sub ((v 17) (v 18))) (18 \
           17) () 0 0 0 0) 5 () (k 11) (18 17) () 0 0 0 0) () 0 () () ())"
          (quote (residual 42 () ())))
        (list "nested-layout"
          "((let ((17 (k 47)) (18 (k 5))) (mcall (lam 5) ((5 5)) ((lam 4 18 17))) ()) ((4 () (sop %sub ((v 17) (v \
           18))) (18 17) () 0 0 0 0) 5 (7) (ucall (v 7) ((4 4)) ()) () (0) 0 0 0 0) () 0 () () ())"
          (quote (residual 42 () ())))
        (list "sibling-layouts"
          "((let ((17 (k 47)) (18 (k 5))) (mcall (lam 5) ((5 5)) ((lam 4 18 17) (lam 6 17 18))) ()) (((4 () (v 17) (18 \
           17) () 0 0 0 0) 6 () (v 18) (17 18) () 0 0 0 0) 5 (7 8) (sop %sub ((ucall (v 7) ((4 4)) ()) (ucall (v 8) \
           ((6 6)) ()))) () (0 0) 0 0 0 0) () 0 () () ())"
          (quote (residual 42 () ())))
        (list "redirect-reordered"
          "((let ((17 (k 47)) (18 (k 5))) (mcall (lam 5 18 17) ((5 4)) ()) ()) ((4 () (sop %sub ((v 17) (v 18))) (17 \
           18) () 0 0 0 0) 5 () (k 11) (18 17) () 0 0 0 0) () 0 () () ())"
          (quote (refused candidate-captures)))
        (list "changed-capture-ucall" (captures "ucall" "(18)") (quote (refused candidate-captures)))
        (list "changed-capture-mcall" (captures "mcall" "(18)") (quote (refused candidate-captures)))
        (list "dropped-capture-ucall" (captures "ucall" "()") (quote (refused candidate-captures)))
        (list "dropped-capture-mcall" (captures "mcall" "()") (quote (refused candidate-captures)))
        (list "exact-ucall" (arity "ucall" "((k 1))") (quote (residual 42 () ())))
        (list "short-ucall" (arity "ucall" "()") (quote (refused missing-argument)))
        (list "long-ucall" (arity "ucall" "((k 1) (k 2))") (quote (refused extra-argument)))
        (list "exact-captured-call" (captured-call "((k 1))") (quote (residual 1 () ())))
        (list "short-captured-call" (captured-call "()") (quote (refused missing-argument)))
        (list "long-captured-call" (captured-call "((k 1) (k 2))") (quote (refused extra-argument)))
        (list "short-mcall" (arity "mcall" "()") (quote (refused missing-argument)))
        (list "long-mcall" (arity "mcall" "((k 1) (k 2))") (quote (refused extra-argument)))
        (list "conflicting-owner" (dispatch "ucall" "((5 5) (5 4))") (quote (refused duplicate-candidate)))
        (list "conflicting-redirect" (dispatch "mcall" "((5 4) (5 5))") (quote (refused duplicate-candidate)))
        (list "repeated-owner" (dispatch "mcall" "((5 5) (4 4) (5 5))") (quote (refused duplicate-candidate)))
        (list "candidate-empty" (dispatch "ucall" "()") (quote (refused no-candidate)))
        (list "candidate-atom" (dispatch "mcall" "(5)") (quote (refused invalid-candidate)))
        (list "candidate-dotted" (dispatch "ucall" "((5 . 4))") (quote (refused invalid-candidate)))
        (list "candidate-improper-tail" (dispatch "mcall" "((5 4) . bad)") (quote (refused invalid-candidate)))
        (list "candidate-short" (dispatch "ucall" "((5))") (quote (refused invalid-candidate)))
        (list "candidate-extra" (dispatch "mcall" "((5 5 4))") (quote (refused invalid-candidate)))
        (list "candidate-symbol" (dispatch "ucall" "((x 4) (5 5))") (quote (refused invalid-candidate)))
        (list "candidate-result" (dispatch "mcall" "((5 x))") (quote (refused invalid-candidate)))
        (list "candidate-tail" (dispatch "ucall" "((5 5) (4))") (quote (refused invalid-candidate)))
        (list "candidate-after-other" (dispatch "ucall" "((4 4) (5 5))") (quote (residual 42 () ())))
        (list "missing-owner" (dispatch "ucall" "((4 5))") (quote (refused no-candidate)))
        (list "missing-body" (dispatch "mcall" "((5 7))") (quote (refused (no-lambda 7))))
        (list "duplicate-parameter" (lookup "5" "(5 (7 7) (v 7) () (0 0) foo 1 0 0)")
          (quote (refused duplicate-entry-id)))
        (list "shared-id-bits" (lookup "5" "(5 (0 1048576 -1 1 -1048576) (k 42) () (0 0 0 0 0) foo 1 0 0)")
          (quote (residual (quote fn) () ())))
        (list "deep-duplicate-id" (lookup "5" "(5 (0 1048576 -1048576 0) (k 42) () (0 0 0 0) foo 1 0 0)")
          (quote (refused duplicate-entry-id)))
        (list "duplicate-capture" (lookup "5" "(5 () (v 7) (7 7) () foo 1 0 0)") (quote (refused duplicate-entry-id)))
        (list "capture-as-parameter" (lookup "5" "(5 (7) (v 7) (7) (0) foo 1 0 0)")
          (quote (refused duplicate-entry-id)))
        (list "invalid-parameter" (lookup "5" "(5 (x) (k 42) () (0) foo 1 0 0)") (quote (refused invalid-entry-id)))
        (list "invalid-capture" (lookup "5" "(5 () (k 42) (x) () foo 1 0 0)") (quote (refused invalid-entry-id)))
        (list "parameter-atom" (lookup "5" "(5 7 (k 42) () (0) foo 1 0 0)") (quote (refused invalid-entry-id)))
        (list "capture-atom" (lookup "5" "(5 () (k 42) 7 () foo 1 0 0)") (quote (refused invalid-entry-id)))
        (list "mode-atom" (lookup "5" "(5 (7) (k 42) () 1 foo 1 0 0)") (quote (refused parameter-modes)))
        (list "lift-unit" "((lam 5) (5 () (k 42) () () foo 0 0 0) () 0 () () ())" (quote (residual foo () ())))
        (list "lift-anonymous" "((lam 5) (5 () (k 42) () () 0 0 0 0) () 0 () () ())"
          (quote (residual (fn () 42) () ())))
        (list "local-call" (local "(ucall (lam 5) ((5 5)) ())") (quote (residual 42 () ())))
        (list "local-memo" (local "(mcall (lam 5) ((5 5)) ())") (quote (residual 42 () ())))
        (list "local-escape" (local "(lam 5)") (quote (refused unplanned-lift)))
        (list "local-code" (local "(code (lam 5))") (quote (refused unplanned-lift)))
        (list "local-operand" (local "(dop %cons ((lam 5) (k 0)))") (quote (refused unplanned-lift)))
        (list "negative-plan" (lookup "5" "(5 () (k 42) () () -1 1 0 0)") (quote (refused entry-name)))
        (list "name-int" (lookup "5" "(5 () (k 42) () () 7 1 0 0)") (quote (refused entry-name)))
        (list "name-list" (lookup "5" "(5 () (k 42) () () (foo) 1 0 0)") (quote (refused entry-name)))
        (list "entry-short" (lookup "5" "(5 () (k 42) () () foo 1 0)") (quote (refused entry-fields)))
        (list "entry-improper" (lookup "5" "(5 () (k 42) () () foo 1 0 0 . bad)") (quote (refused entry-fields)))
        (list "entry-extra" (lookup "5" "(5 () (k 42) () () foo 1 0 0 4)") (quote (refused entry-fields)))
        (list "line-symbol" (lookup "5" "(5 () (k 42) () () foo 1 x 0)") (quote (refused line-parameter)))
        (list "uncalled-mode" (lookup "5" "(5 (7) (k 42) () () foo 1 0 0)") (quote (refused parameter-modes)))
        (list "line-negative" (lookup "5" "(5 (7) (k 42) () (0) foo 1 -1 0)") (quote (refused line-parameter)))
        (list "line-outside" (lookup "5" "(5 (7) (k 42) () (0) foo 1 2 0)") (quote (refused line-parameter)))
        (list "line-last" (lookup "5" "(5 (7 8) (k 42) () (0 2) foo 6 2 1)") (quote (residual (quote fn) () ())))
        (list "whole-reserved" (lookup "5" "(5 () (k 42) () () foo 3 0 0)") (quote (refused whole-mode)))
        (list "whole-high" (lookup "5" "(5 () (k 42) () () foo 16 0 0)") (quote (refused whole-mode)))
        (list "result-invalid" (lookup "5" "(5 () (k 42) () () foo 1 0 2)") (quote (refused result-mode)))
        (list "result-captured" (lookup "5" "(5 () (k 42) (6) () foo 1 0 1)") (quote (refused captured-result)))
        (list "redirect-parameters"
          "((ucall (lam 5) ((5 4)) ()) ((4 7 (k 11) () () bar 1 0 0) 5 () (k 42) () () foo 1 0 0) () 0 () () ())"
          (quote (refused invalid-entry-id)))
        (list "redirect-name"
          "((mcall (lam 5) ((5 4)) ()) ((4 () (k 11) () () 7 1 0 0) 5 () (k 42) () () foo 1 0 0) () 0 () () ())"
          (quote (refused entry-name)))
        (list "redirect-result"
          "((ucall (lam 5) ((5 4)) ()) ((4 () (k 11) () () bar 1 0 2) 5 () (k 42) () () foo 1 0 0) () 0 () () ())"
          (quote (refused result-mode)))
        (list "valid-leaf" (lookup "5" fork) (quote (residual (quote fn) () ())))
        (list "missing-leaf" (lookup "6" leaf) (quote (refused (no-lambda 6))))
        (list "missing-prefix" (lookup "7" fork) (quote (refused (no-lambda 7)))))
      "()")))
(define (kind-probe term kinds) (-> (sym sym) sym)
  (cat (list "(" term " (-1 () (k 0) () () 0 0 0 0) ((1 x 0) (2 run 0) (3 next 0)) 0 () () " kinds ")")))
(define (joined-range-laws maker) (-> (sym) (seq Law))
  (projection-examples maker
    (list
      (list "grown-block-size"
        (kind-probe "(let ((4 (dop %grown ((v 1) (k 7) (k 0))))) (dop %cons ((v 4) (v 4))) ())" "()")
        (quote (residual (let ((v%%1 (%grown x 7 0))) (%cons v%%1 v%%1)) () ((v%%1 ptr 16 7 0)))))
      (list "joined-integer-range" (kind-probe "(let ((4 (dif (v 1) (k 3) (k 4)))) (dop %cons ((v 4) (v 4))) ())" "()")
        (quote (residual (let ((v%%1 (if x 3 4))) (%cons v%%1 v%%1)) () ((v%%1 int 1 3 4)))))
      (list "joined-mixed-range"
        (kind-probe "(let ((4 (dif (v 1) (k 3) (k symbol)))) (dop %cons ((v 4) (v 4))) ())" "()")
        (quote (residual (let ((v%%1 (if x 3 (quote symbol)))) (%cons v%%1 v%%1)) ()
                 ((v%%1 U158361882%415107393 5 3 3))))))
    "()"))
(define (kind-laws maker) (-> (sym) (seq Law))
  (let* ((call "(dif (dop %eq? ((dop %kind ((dcall (v 2) ((v 1))))) (k int))) (k 42) (k 17))")
         (add "(dif (dop %eq? ((dop %kind ((dop %add ((v 1) (k 1))))) (k int))) (k 42) (k 17))")
         (unused
           "(let ((4 (dop %eq? ((dop %kind ((dcall (v 2) ((v 1))))) (dop %kind ((dcall (v 3) ((v 1))))))))) (k 42) \
            ())"))
    (projection-examples maker
      (list (list "op-kind" (kind-probe add "()") (quote (residual 42 () ())))
        (list "known-head" (kind-probe "(dop %car ((k (3 . 4))))" "()") (quote (residual 3 () ())))
        (list "known-tail" (kind-probe "(dop %cdr ((k (3 . 4))))" "()") (quote (residual 4 () ())))
        (list "keep-empty-head" (kind-probe "(dop %car ((k ())))" "()") (quote (residual (%car (quote ())) () ())))
        (list "keep-unknown-tail" (kind-probe "(dop %cdr ((v 1)))" "()") (quote (residual (%cdr x) () ())))
        (list "known-zero" (kind-probe "(dop %mul ((k 0) (k 3)))" "()") (quote (residual 0 () ())))
        (list "known-negative" (kind-probe "(dop %sub ((k 0) (k 3)))" "()") (quote (residual -3 () ())))
        (list "keep-wrong-int" (kind-probe "(dop %add ((k abc) (k 3)))" "()")
          (quote (residual (%add (quote abc) 3) () ())))
        (list "keep-zero-divisor" (kind-probe "(dop %div ((k 3) (k 0)))" "()") (quote (residual (%div 3 0) () ())))
        (list "equality-kind" (kind-probe "(dop %kind ((dop %eq? ((v 1) (k 7)))))" "()")
          (quote (residual (quote int) () ())))
        (list "equality-null" (kind-probe "(dop %null? ((dop %eq? ((v 1) (k 7)))))" "()") (quote (residual 0 () ())))
        (list "equality-effect" (kind-probe "(dop %kind ((dop %eq? ((dcall (v 2) ((v 1))) (k 7)))))" "()")
          (quote (residual (let ((v%%1 (run x))) (quote int)) ()
                   ((v%%1 open 255 -2305843009213693952 2305843009213693952)))))
        (list "equality-arm"
          (kind-probe "(dif (dop %eq? ((dop %kind ((v 1))) (k int))) (dop %kind ((v 1))) (k miss))" "()")
          (quote (residual (if (%eq? (%kind x) (quote int)) (quote int) (quote miss)) () ())))
        (list "op-override" (kind-probe add "((%add 4))") (quote (refused reserved-kind-name)))
        (list "duplicate-kind" (kind-probe call "((run 4) (run 1))") (quote (refused duplicate-kind-name)))
        (list "bad-kind-mask" (kind-probe call "((run 2))") (quote (refused invalid-kind-mask)))
        (list "bad-kind-row" (kind-probe call "((run 1 4))") (quote (refused invalid-kind-row)))
        (list "known-call-kind" (kind-probe call "((run 4))")
          (quote (residual (let ((v%%1 (run x))) 17) () ((v%%1 open 255 -2305843009213693952 2305843009213693952)))))
        (list "unknown-call-kind" (kind-probe call "()")
          (quote (residual (if (%eq? (%kind (run x)) (quote int)) 42 17) () ())))
        (list "discard-in-order" (kind-probe unused "()")
          (quote (residual (let ((v%%1 (run x))) (let ((v%%2 (next x))) 42)) ()
                   ((v%%2 open 255 -2305843009213693952 2305843009213693952)
                    (v%%1 open 255 -2305843009213693952 2305843009213693952))))))
      "()")))
(define (early-branch-laws maker) (-> (sym) (seq Law))
  (let ((answer (quote (residual 42 () ()))))
    (projection-examples maker
      (list
        (list "static-test-needs-fact"
          "((sif (v 2) (k 42) (k 9)) (-1 () (k 0) () () 0 0 0 0) ((1 src 1) (2 flag 0)) 0 () () ())"
          (quote (refused dynamic-test)))
        (list "static-dead-escape" "((sif (k 0) (v 1) (k 42)) (-1 () (k 0) () () 0 0 0 0) ((1 src 1)) 0 () () ())"
          answer)
        (list "early-pair-test" "((dif (v 1) (k 42) (v 1)) (-1 () (k 0) () () 0 0 0 0) ((1 src 1)) 0 () () ())" answer)
        (list "early-tail-call"
          "((mcall (lam 5) ((5 5)) ((dop %cdr ((dop %cdr ((v 1))))))) (5 (7) (sif (dop %null? ((v 7))) (k 42) (k 9)) \
           () (1) () 0 0 0) ((1 src 1)) 0 () () ())"
          answer)
        (list "known-id-bit"
          "((sif (dop %eq ((dop %and ((dop %shr ((k 6) (k 1))) (k 1))) (k 1))) (k 42) (v 1)) (-1 () (k 0) () () 0 0 0 \
           0) ((1 src 1)) 0 () () ())"
          answer)
        (list "unknown-id-bit"
          "((sif (dop %eq ((dop %and ((v 2) (k 1))) (k 1))) (k 42) (k 9)) (-1 () (k 0) () () 0 0 0 0) ((1 src 1) (2 id \
           0)) 0 () () ())"
          (quote (refused dynamic-test)))
        (list "early-disjoint"
          "((dif (dop %eq? ((v 1) (k token))) (v 1) (k 42)) (-1 () (k 0) () () 0 0 0 0) ((1 src 1)) 0 () () ())"
          answer))
      "((src (alive x) syntax))")))
(define (free-row-laws maker) (-> (sym) (seq Law))
  (let ((cases
          (quote ((free-dynamic "((1 src 0))" (residual src () ()))
                  (free-static "((1 src 1))" (residual 42 () ()))
                  (free-negative-mode "((1 src -1))" (refused invalid-input-mode))
                  (free-extra-mode "((1 src 2))" (refused invalid-input-mode))
                  (free-symbol-mode "((1 src late))" (refused invalid-input-mode))
                  (free-extra-field "((1 src 0 extra))" (refused invalid-free-row))
                  (free-missing-mode "((1 src))" (refused invalid-free-row))
                  (free-bad-name "((1 (src) 0))" (refused invalid-free-row))
                  (free-dotted "((1 src 0) . tail)" (refused invalid-free-list))
                  (free-id-twice "((1 src 0) (1 dst 0))" (refused duplicate-entry-id))
                  (free-name-twice "((1 src 0) (2 src 1))" (refused duplicate-free-name))))))
    (projection-examples maker
      (map
        (fn (c)
          (list (name-in c) (cat (list "((v 1) (-1 () (k 0) () () 0 0 0 0) " (text-or-empty (kid c 1)) " 0 () () ())"))
            (kid c 2)))
        (all-kids cases))
      "((src 42))")))
(define (input-laws img maker) (-> (sym sym) (seq Law))
  (let* ((cases
           (quote ((unknown-marker "((src (danger x) syntx))" invalid-input-marker)
                   (extra-marker "((src x syntax extra))" invalid-input-marker)
                   (dotted-marker "((src x . syntax))" invalid-input-marker)
                   (missing-value "((src))" missing-input-value)
                   (duplicate-name "((src (danger x) syntax) (src 42))" duplicate-input)
                   (dotted-inputs "((src 42) . tail)" invalid-input-list)
                   (invalid-name "(((src) 42))" invalid-input-name))))
         (jobs
           (concat-map
             (fn (c)
               (let ((n (name-in c)) (rows (text-or-empty (kid c 1))))
                 (list (mix-text-job img (%symcat "mix-" n) "mix" (quote (%cons src x)) rows)
                   (spec-job maker (%symcat "spec-" n) "spec-given"
                     "((v 1) (-1 () (k 0) () () 0 0 0 0) ((1 src 1)) 0 () () ())" rows))))
             (all-kids cases)))
         (outs (in-groups (projection-jobs jobs) 2)))
    (concat-map
      (fn (p)
        (let* ((n (name-in (%car p)))
               (label (%symcat "spec-" n))
               (expected (%sys-show (list (quote refused) (kid (%car p) 2)))))
          (list (Law (%symcat "mix-" n) (same-or "input rejection " (text-nth (%cdr p) 0) expected))
            (Law label (same-or "input rejection " (text-nth (%cdr p) 1) expected)))))
      (zip (all-kids cases) outs))))
(define (pair-origin-laws maker) (-> (sym) (seq Law))
  (let* ((ann (fn (t) (cat (list "(" t " (-1 () (k 0) () () 0 0 0 0) ((1 src 1)) 0 () () ())"))))
         (input "((src (danger x) syntax))")
         (tail (ann "(sop %cdr ((v 1)))"))
         (bad
           (list (list "built-quote" (ann "(sop %cdr ((sop %cons ((k quote) (v 1)))))") input)
             (list "built-k" (ann "(dop %cdr ((sop %cons ((k k) (v 1)))))") input)
             (list "extra-quoted" tail "((src (quote x (danger y)) syntax))")
             (list "extra-constant" tail "((src (k x (danger y)) syntax))")))
         (outs
           (projection-jobs
             (map (fn (c) (spec-job maker (name-in c) "spec-given" (text-or-empty (kid c 1)) (text-or-empty (kid c 2))))
               bad)))
         (answer (quote (residual (quote (1 2)) () ())))
         (field (ann "(sop %car ((sop %cdr ((v 1)))))")))
    (app (map (fn (p) (refused-syntax (name-in (%car p)) (%cdr p))) (zip bad outs))
      (app
        (projection-examples maker
          (list (list "data-head" (ann "(sop %car ((sop %cons ((k (1 2)) (v 1)))))") answer)
            (list "data-tail" (ann "(dop %cdr ((sop %cons ((v 1) (k (1 2))))))") answer))
          input)
        (app (projection-examples maker (list (list "quoted-field" field answer)) "((src (quote (1 2)) syntax))")
          (app (projection-examples maker (list (list "constant-field" field answer)) "((src (k (1 2)) syntax))")
            (projection-examples maker
              (list
                (list "byte-tail" (ann "(sop %symbytes ((sop %cons ((k 65) (v 1)))))")
                  (quote (residual (quote ABC) () ()))))
              "((src (66 67) syntax))")))))))
(define (branch-laws maker) (-> (sym) (seq Law))
  (let* ((ann
           "((dif (dop %eq? ((dop %car ((v 1))) (k alive))) (k 42) (v 1)) (-1 () (k 0) () () 0 0 0 0) ((1 src 1)) 0 () \
            () ())")
         (outs
           (projection-jobs
             (list (spec-job maker "dead-escape" "spec-given" ann "((src (alive x) syntax))")
               (spec-job maker "live-escape" "spec-given" ann "((src (dead x) syntax))"))))
         (good (text-nth outs 0))
         (bad (text-nth outs 1)))
    (list
      (Law (quote eliminated-escape)
        (if (if (residual-output? good #t) (same-data? (read-data good) (quote (residual 42 () ()))) #f)
          #t
          (shorten good)))
      (refused-syntax "reachable-escape" bad))))
(define (projection-tools) (list (mix-image) (list (qx) (quote show) (quote maker) (quote x.lua))))
(define (nested-branch-laws maker) (-> (sym) (seq Law))
  (maker-examples maker "clean"
    (quote ((duplicate-residual-unit "(let ((f (fn () 1)) (f (fn () 2))) (f))" (refused duplicate-residual-binder))
            (duplicate-residual-parameter "(let ((a (fn (x) (b x))) (b (fn (x) x))) (a 1))"
              (refused duplicate-residual-binder))
            (duplicate-residual-continuation "(let ((a (fn (x) (shift x x)))) (a 1))"
              (refused duplicate-residual-binder))
            (missing-residual-argument "(let ((g (fn (x) 42))) (g))" (refused residual-arity))
            (extra-residual-argument "(let ((g (fn (x) 42))) (g 2 3))" (refused residual-arity))
            (nil-or-itself "(let () (out (let ((v (f x))) (if (%null? v) (quote ()) v))))" (out (f x)))
            (false-or-itself "(let () (out (let ((v (f x))) (if (%eq? v 0) 0 v))))" (out (f x)))
            (true-or-itself "(let () (out (let ((v (f x))) (if (%eq? v 0) 1 v))))"
              (let ((v (f x))) (out (if (%eq? v 0) 1 v))))
            (said-of-a-proven-int
              "(let ((h (fn (x%1) (let ((v%2 (%add x%1 1))) (if (%lt v%2 5) (out (%said-int v%2) (g v%2)) (h \
               (%said-int v%2))))))) (h (f 1)))"
              (let
                ((h
                   (fn (v%%449)
                     (let ((v%%450 (%add v%%449 1))) (if (%lt v%%450 5) (out v%%450 (g v%%450)) (h v%%450))))))
                (h (f 1))))
            (said-of-any-value
              "(let ((h (fn (x%1) (let ((v%2 (g x%1))) (out (%said-int v%2) (g v%2)))))) (all (h (f 1)) (h (f 2))))"
              (let ((h (fn (v%%449) (let ((v%%450 (g v%%449))) (out (%said-int v%%450) (g v%%450))))))
                (all (h (f 1)) (h (f 2)))))
            (allocated-width "(let () (let ((b (%alloc n))) (if (%le n (%len b)) (keep b) (miss b))))"
              (keep (%alloc n)))
            (filled-width "(let () (let ((b (%filled n x))) (if (%le n (%len b)) (keep b) (miss b))))"
              (keep (%filled n x)))
            (grown-width "(let () (let ((b (%grown a n 0))) (if (%le n (%len b)) (keep b) (miss b))))"
              (keep (%grown a n 0)))
            (other-width "(let () (let ((b (%grown a n 0))) (if (%le m (%len b)) (keep b) (miss b))))"
              (let ((b (%grown a n 0))) (if (%le m (%len b)) (keep b) (miss b))))
            (conditional-width "(let () (if (%le (if (%lt n m) n m) (%len b)) (keep b) (miss b)))"
              (if (%le (if (%lt n m) n m) (%len b)) (keep b) (miss b)))
            (conditional-size "(let () (if (%eq? (%len b) (if (%lt n m) n m)) (keep b) (miss b)))"
              (if (%eq? (%len b) (if (%lt n m) n m)) (keep b) (miss b)))
            (masked-distance
              "(let () (let ((n (%said-int a))) (if (%le 2 n) (let ((j (%add 2 (%and (%sub n 2) 15)))) (if (%le j n) \
               (keep j) (miss j))) 0)))"
              (let ((n (%said-int a))) (if (%le 2 n) (keep (%add 2 (%and (%sub n 2) 15))) 0)))
            (negative-distance
              "(let () (let ((n (%said-int a))) (let ((j (%add 2 (%and (%sub n 2) 15)))) (if (%le j n) (keep j) (miss \
               j)))))"
              (let ((n (%said-int a))) (let ((j (%add 2 (%and (%sub n 2) 15)))) (if (%le j n) (keep j) (miss j)))))
            (one-body-two-types
              "(let ((a (fn (p%int) (let ((q (%store m 2 p%int))) (%load m 1)))) (b (fn (l%is8) (let ((r (%store m 2 \
               l%is8))) (%load m 1))))) (out (a x) (a y) (b (f z)) (b (f w))))"
              (let ((a (fn (v%%129) (let ((q (%store m 2 v%%129))) (%load m 1)))))
                (let ((b (fn (v%%193) (let ((r (%store m 2 v%%193))) (%load m 1)))))
                  (out (a x) (a y) (b (f z)) (b (f w))))))
            (one-body-one-type
              "(let ((a (fn (p%int) (let ((q (%store m 2 p%int))) (%load m 1)))) (b (fn (l%int) (let ((r (%store m 2 \
               l%int))) (%load m 1))))) (out (a x) (a y) (b (f z)) (b (f w))))"
              (let ((a (fn (v%%129) (let ((q (%store m 2 v%%129))) (%load m 1)))))
                (out (a x) (a y) (a (f z)) (a (f w)))))
            (exact-residual-argument "(let ((g (fn (x) 42))) (g 2))" 42)
            (fold-alias-loop
              "(let ((w (fn (a) (if (%lt a 1) a (step (%sub a 1) (%add a 2))))) (step (fn (n b) (if (%lt n 1) b (step \
               (%sub n 1) (%add b 2)))))) (out (w x) (w y)))"
              (let ((step (fn (n b) (if (%lt n 1) b (step (%sub n 1) (%add b 2)))))) (out (step x x) (step y y))))
            (fold-alias-first-arm
              "(let ((w (fn (a) (if (%lt 0 a) (step (%sub a 1) (%add a 2)) a))) (step (fn (n b) (if (%lt 0 n) (step \
               (%sub n 1) (%add b 2)) b)))) (out (w x) (w y)))"
              (let ((step (fn (n b) (if (%lt 0 n) (step (%sub n 1) (%add b 2)) b)))) (out (step x x) (step y y))))
            (fold-alias-once
              "(let ((w (fn (a) (if (%lt a 1) a (step (%sub a 1) (%add a 2))))) (step (fn (n b) (if (%lt n 1) b (step \
               (%sub n 1) (%add b 2)))))) (out (w (f x)) (w (g y))))"
              (let ((step (fn (n b) (if (%lt n 1) b (step (%sub n 1) (%add b 2))))))
                (let ((v%%1 (f x))) (out (step v%%1 v%%1) (let ((v%%2 (g y))) (step v%%2 v%%2))))))
            (keep-different-loop
              "(let ((w (fn (a) (if (%lt a 1) a (step (%sub a 1) 3)))) (step (fn (n b) (if (%lt n 1) b (step (%sub n \
               1) (%add b 2)))))) (out (w x) (w y)))"
              (let ((step (fn (n b) (if (%lt n 1) b (step (%sub n 1) (%add b 2))))))
                (let ((w (fn (a) (if (%lt a 1) a (step (%sub a 1) 3))))) (out (w x) (w y)))))
            (refine-recursive-units
              "(let ((a (fn (xa) (b (%sub xa 1)))) (b (fn (xb) (if xb (a xb) 17))) (c (fn (xc) (c (%add xc 1)))) (d \
               (fn (xd) (a xd)))) (if y (d x) (c x)))"
              (let ((a (fn (xa) (let ((v%%129 (%sub xa 1))) (if v%%129 (a v%%129) 0)))) (c (fn () (c))))
                (if y (let ((v%%1 (a x))) 17) (c))))
            (share-load-argument "(let ((twice (fn (x) (%add x x)))) (twice (%load b 0)))"
              (let ((v%%1 (%load b 0))) (%add v%%1 v%%1)))
            (share-opaque-argument "(let ((twice (fn (x) (%add x x)))) (twice (opaque k)))"
              (let ((v%%1 (opaque k))) (%add v%%1 v%%1)))
            (ordered-arguments "(let ((rev (fn (x y) (%sub y x)))) (rev (left x) (right y)))"
              (let ((v%%1 (left x))) (%sub (right y) v%%1)))
            (single-argument-write
              "(let ((twice (fn (x) (%add x x)))) (let ((b (%alloc 1))) (let ((u (%store b 0 0))) (let ((r (twice (let \
               ((v (%store b 0 (%add (%load b 0) 1)))) (%load b 0))))) (%cons r (%load b 0))))))"
              (%cons 2 1))
            (unused-argument-write
              "(let ((skip (fn (x) 7))) (let ((b (%alloc 1))) (let ((u (%store b 0 0))) (let ((r (skip (%store b 0 \
               9)))) (%cons r (%load b 0))))))"
              (%cons 7 9))
            (capture-evaluated-argument "(let ((wrap (fn (x) (fn (y) (%add x y))))) (wrap (opaque k)))"
              (let ((v%%1 (opaque k))) (fn (v%%2) (%add v%%1 v%%2))))
            (read-before-argument-write
              "(let ((rev (fn (x y) (%sub y x)))) (let ((b (%alloc 1))) (let ((u (%store b 0 2))) (rev (%load b 0) \
               (let ((q (%store b 0 9))) (%load b 0))))))"
              7)
            (capture-before-write
              "(let ((wrap (fn (x) (fn (y) (%add x y))))) (let ((b (%alloc 1))) (let ((u (%store b 0 2))) (let ((f \
               (wrap (%load b 0)))) (let ((q (%store b 0 9))) (f 1))))))"
              3)
            (refine-call-chain
              "(let ((a (fn (xa) (c xa))) (b (fn (xb) (d xb))) (c (fn (xc) (e xc))) (d (fn (xd) (f xd))) (e (fn (xe) \
               (%add xe 1))) (f (fn (xf) (%sub xf 1)))) (if p (a x) (b x)))"
              (if p (%add x 1) (%sub x 1)))
            (share-either-arm "(let () (if (%eq? x y) (%car p) (%cdr (%car p))))"
              (let ((v%%1 (%car p))) (if (%eq? x y) v%%1 (%cdr v%%1))))
            (share-after-predicate "(let () (f (%null? x) (%car p) (%car p)))"
              (let ((v%%1 (%car p))) (f (%null? x) v%%1 v%%1)))
            (keep-conditional-read "(let () (if (%eq? x y) (%car p) 0))" (if (%eq? x y) (%car p) 0))
            (keep-different-fields "(let () (if x (%car p) (%cdr p)))" (if x (%car p) (%cdr p)))
            (keep-test-load "(let () (if (%load b i) (%car p) (%cdr (%car p))))"
              (if (%load b i) (%car p) (%cdr (%car p))))
            (keep-test-argument "(let () (if (%eq? (f p) y) (%car p) (%cdr (%car p))))"
              (if (%eq? (f p) y) (%car p) (%cdr (%car p))))
            (share-head "(let () (%cons (%car p) (%car p)))" (let ((v%%1 (%car p))) (%cons v%%1 v%%1)))
            (share-name-collision
              "(let () (fn (partm%1 partm%2 partm%3) (f (%car p) (%car p) partm%1 partm%2 partm%3)))"
              (fn (v%%1 v%%2 v%%3) (let ((v%%4 (%car p))) (f v%%4 v%%4 v%%1 v%%2 v%%3))))
            (share-path "(let () (%cons (%cdr (%cdr p)) (%cdr (%cdr p))))"
              (let ((v%%1 (%cdr p))) (let ((v%%2 (%cdr v%%1))) (%cons v%%2 v%%2))))
            (share-callee "(let () ((%car p) (%car p)))" (let ((v%%1 (%car p))) (v%%1 v%%1)))
            (share-after-name "(let () (f p (%car p) (%car p)))" (let ((v%%1 (%car p))) (f p v%%1 v%%1)))
            (share-after-constant "(let () (f (quote left) (%cdr p) (%cdr p)))"
              (let ((v%%1 (%cdr p))) (f (quote left) v%%1 v%%1)))
            (keep-load-first "(let () (f (%load p i) (%cdr p) (%cdr p)))" (f (%load p i) (%cdr p) (%cdr p)))
            (keep-call-first "(let () (f (g x) (%car p) (%car p)))" (f (g x) (%car p) (%car p)))
            (keep-branch-first "(let () (if x (%car p) (%cdr p)))" (if x (%car p) (%cdr p)))
            (share-test "(let () (if (%null? (%cdr p)) 0 (%car (%cdr p))))"
              (let ((v%%1 (%cdr p))) (if (%null? v%%1) 0 (%car v%%1))))
            (share-branch "(let () (if x (%cons (%car p) (%car p)) 0))"
              (if x (let ((v%%1 (%car p))) (%cons v%%1 v%%1)) 0))
            (share-after-store "(let () (%cons (%store a 0 1) (%cons (%car p) (%car p))))"
              (%cons (%store a 0 1) (let ((v%%1 (%car p))) (%cons v%%1 v%%1))))
            (separate-loads "(let () (%cons (%load p i) (%load p i)))" (%cons (%load p i) (%load p i)))
            (separate-calls "(let () (%cons (%car (f p)) (%car (f p))))" (%cons (%car (f p)) (%car (f p))))
            (separate-quote "(let () (%cons (%car p) (quote (%car p))))" (%cons (%car p) (quote (%car p))))
            (separate-scope "(let () (%cons (%car p) (let ((p (f q))) (%car p))))"
              (%cons (%car p) (let ((p (f q))) (%car p))))
            (separate-fn "(let () (%cons (%car p) (fn (p) (%car p))))" (%cons (%car p) (fn (p) (%car p))))
            (nested-load "(let () (if (if (%lt q 0) (%load p i) 0) y (if (%lt q 0) y 3)))"
              (if (%lt q 0) (if (%load p i) y y) 3))
            (same-slot-test "(let () (if (%slot p i) 7 7))" (if (%slot p i) 7 7))
            (same-div-test "(let () (if (%div q r) 7 7))" (if (%div q r) 7 7))
            (nested-values "(let () (if (if (%lt q 0) r 0) x (if (%lt q 0) y 3)))" (if (%lt q 0) (if r x y) 3))
            (nested-quoted "(let () (if (if (%lt q 0) r 0) (quote yes) (if (%lt q 0) (quote no) 3)))"
              (if (%lt q 0) (if r (quote yes) (quote no)) 3))
            (nested-reuse "(let () (if (if (%lt q 0) r 0) (%add x x) (if (%lt q 0) (%add x y) 3)))"
              (if (%lt q 0) (if r (%add x x) (%add x y)) 3))
            (nested-effect "(let () (if (if (%lt q 0) (r x) 0) y (if (%lt q 0) y 3)))" (if (%lt q 0) (if (r x) y y) 3))
            (nested-pure "(let () (if (if (%lt q 0) r 0) y (if (%lt q 0) y 3)))" (if (%lt q 0) y 3))
            (nested-order "(let () (if (if (%lt q 0) r 0) (%sub y x) (if (%lt q 0) (%sub x y) 3)))"
              (if (%lt q 0) (if r (%sub y x) (%sub x y)) 3))
            (nested-callee "(let () (if (if (%lt q 0) r 0) (x 4) (if (%lt q 0) (y 4) 3)))"
              (if (%lt q 0) (if r (x 4) (y 4)) 3))))
    "()"))
(define (static-op-laws img) (-> (sym) (seq Law))
  (let* ((cases
           (quote ((fold-int-tree (%add 3 (%shl 1 4)) (k 19))
                   (fold-symbol-byte (%symbyte (quote abc) 1) (k 98))
                   (fold-byte-index (%symbyte (quote abc) (%sub 2 2)) (k 97))
                   (keep-wrong-byte (%symbyte 7 0) (sop %symbyte ((k 7) (k 0))))
                   (keep-static-pair (%cons 1 2) (sop %cons ((k 1) (k 2))))
                   (keep-partial-op (%div 10 0) (sop %div ((k 10) (k 0)))))))
         (jobs (map (fn (c) (on-image img (name-in c) (list (quote bta) (kid c 1) (quote ())))) cases)))
    (map
      (fn (p)
        (let ((c (%car p)) (got (kid (read-data (%cdr p)) 0)))
          (Law (name-in c) (if (same-data? got (kid c 2)) #t (%sys-show got)))))
      (zip cases (projection-jobs jobs)))))
(define (projection-contracts img maker) (-> (sym sym) (seq Law))
  (concat
    (list (static-op-laws img) (series-laws) (list (job-deadline-law) (job-tree-law)) (release-laws) (chain-laws)
      (key-contracts) (kind-laws maker) (joined-range-laws maker)
      (maker-examples maker "joined"
        (list
          (list "joined-pair-kind"
            "(quote (half () 0 ((c%1 quote (3 . 4))) (let ((m%group (fn () c%1))) ()) (leaf) ()))"
            (quote (residual (let ((v%%1 (quote (3 . 4)))) v%%1) () ((v%%1 P51907199%478960715 8 0 0))))))
        "")
      (pin-laws maker) (free-row-laws maker) (binding-laws maker) (top-cell-laws maker) (operand-laws maker)
      (entry-laws maker)
      (maker-examples maker "unknown" (quote ((unknown-request "(let () 42)" (refused unknown-maker-request)))) "()")
      (input-laws img maker) (pair-origin-laws maker) (branch-laws maker) (nested-branch-laws maker)
      (early-branch-laws maker))))
(define (projection-laws) (-> () (seq Law))
  (let ((tools (projection-jobs (projection-tools))))
    (projection-contracts (image-of (text-nth tools 0)) (image-of (text-nth tools 1)))))
(define (pure-core) (-> () (seq Law))
  (let ((rs (keep (fn (r) (not (linked-runtime? r))) (RUNTIMES))))
    (if (pair? rs)
      (project-runtimes rs (quote ()) (fn (_img _maker _outs) (app (contract-laws) (reproduction-laws))))
      (list (Law (quote pure-core-complete) "missing core interpreters")))))
(define (pure-laws) (-> () (seq Law))
  (let ((probes (key-probes (linked-names))))
    (project-runtimes (RUNTIMES) probes
      (fn (img maker outs)
        (app (app (stage-type-laws) (key-laws probes outs))
          (app (projection-contracts img maker)
            (app (reproduction-laws) (app (contract-laws) (list (unproved-law) (nameless-law))))))))))
(define (project-runtimes rs probes after)
  (-> ((seq Runtime) (seq KeyProbe) (-> (sym sym (seq Ran)) (seq Law))) (seq Law))
  (let* ((first
           (projection-jobs
             (app (app (projection-tools) (list (facts-job (quote qc/kernel/spec.qc))))
               (map (fn (r) (match r ((Runtime _ job _ _ _) job))) rs))))
         (img (image-of (text-nth first 0)))
         (maker (image-of (text-nth first 1)))
         (spec-ann (facts-text (text-nth first 2)))
         (anns
           (map (fn (p) (match (%car p) ((Runtime _ _ _ _ linked) (if linked (facts-text (%cdr p)) (%cdr p)))))
             (zip rs (projection-jobs (map (fn (r) (match r ((Runtime _ _ _ facts _) (facts img)))) rs)))))
         (rows (map (fn (p) (match (%car p) ((Runtime _ _ rows _ _) (rows (%cdr p))))) (zip rs (drop first 3))))
         (jobs
           (map (fn (p) (steps-job img maker spec-ann (%car p) (%car (%cdr p)) (%cdr (%cdr p))))
             (zip rs (zip rows anns))))
         (keys (len probes))
         (results
           (run-all
             (%cons (spec-job maker "pure-p3" "spec" spec-ann (early-ann spec-ann))
               (app (map probe-job probes) (concat jobs)))))
         (ran (map outcome results))
         (cogen (text-nth ran 0))
         (p3 (verified-output cogen (self-applied cogen spec-ann)))
         (steps (in-groups (drop ran (+ 1 keys)) (+ 2 (len (WRONGS))))))
    (if (not (= (len ran) (+ (+ 1 keys) (* (len rs) (+ 2 (len (WRONGS)))))))
      (list (Law (quote pure-complete) "missing projection results"))
      (app
        (concat-map
          (fn (p) (let ((args (%cdr p))) (steps-of (%car p) (%car args) (%car (%cdr args)) (%cdr (%cdr args)) p3)))
          (zip rs (zip rows (zip anns steps))))
        (after img maker (take (drop results 1) keys))))))
