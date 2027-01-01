;; Classify guest errors before rendering. No user-controlled property
;; reads or comparisons of the formatted text are involved.
(define (import-class r proto rows)
  (if (%null? rows) EMPTY
    (match (%car rows)
      ((ErrRow name slot)
       (if (%eq? proto (%load r slot)) name (import-class r proto (%cdr rows)))))))
;; Snapshot the preload's own function prototypes before the next script
;; can reassign a binding. Read data entries only, without invoking getters.
(define (import-data o k)
  (let ((e (find o k)))
    (if (or (%null? e) (accessor? e)) (quote ()) (%load e 1))))
(define (import-constructors r body)
  (pick
    (fn (name)
      (let* ((f (import-data (realm-g r) name))
             (proto (if (js-fn? f) (import-data f (quote prototype)) (quote ()))))
        (if (and (cls? proto (quote object)) (%eq? f (import-data proto (quote constructor))))
          (%cons proto name) (quote ()))))
    (fn-decl-names body)))
(define (import-custom proto classes)
  (cond
    ((%null? classes) EMPTY)
    ((%eq? proto (%car (%car classes))) (%cdr (%car classes)))
    (else (import-custom proto (%cdr classes)))))
(define (import-type v)
  (if (cls? v (quote error))
    (import-class (cur-realm) (%load v 1)
      (%cons (ErrRow (quote Error) (R-ERRP))
        (%cons (ErrRow (quote AggregateError) (R-AGGERRP)) (native-error-rows))))
    (if (cls? v (quote object)) (import-custom (%load v 1) (%load IMPORT-STATE 1)) EMPTY)))
(define IMPORT-STATE (%alloc 2))
(define (import-uncaught why)
  (let* ((phase (%load IMPORT-STATE 0))
         (name (if (%null? phase) EMPTY (import-type why)))
         (said (uncaught why)))
    (if (or (%eq? name EMPTY) (not (pair? said))) said
      (%cons (%cons phase name) (%cdr said)))))
;; js-run-end calls this only after normal completion, draining jobs and
;; checking the module promise. The original tracker removes handled promises.
;; Keep preloads fatal. Their phase is unset until the entry script starts.
(define (import-rejections p ps oldest)
  (let ((said (report-rejections p ps oldest)))
    (if (and (%eq? (%load IMPORT-STATE 0) (quote runtime))
             (pair? said) (%eq? (%car said) THROWN))
      ;; Honor an explicit process.exitCode before tagging successful completion.
      (begin (exit-with (cur-world)) (%cons (quote unhandled-rejection) (%cdr said)))
      said)))
;; Module initialization and linking precede the first evaluation callback.
(define (import-mod-run rec run fill)
  (let ((body (mod-run-fn rec run fill)))
    (fn ()
      (begin
        (if (%eq? (%load IMPORT-STATE 0) (quote resolution))
          (%store IMPORT-STATE 0 (quote runtime)) 0)
        (body)))))
(define (import-run ready parser path tree)
  (let* ((r (run-prim ready)) (calls (callers-of tree)) (body (body-of tree)))
    (js-run-with ready (JSProgram (callers-parse calls parser) path (run-lex (run-program ready)))
      (fn ()
        (begin
          (script-run r (realm-sc (quote primary)) body (quote ()) calls
            (held-vars body (realm-g r)) (realm-lex r) (script-lex body) (quote ()))
          (if (%null? (%load IMPORT-STATE 0))
            (%store IMPORT-STATE 1 (import-constructors r body)) 0)
          (quote ()))))))
;; A child realm can request globals mentioned only in a source string.
;; Keep builtin selection aligned with js-ready's dynamic parser selection.
(define (plain-name? n)
  (if (mem? n READS-CODE) #f (direct-name? n)))
(define (import-scripts parser path tree prepath pre goal)
  (let* ((asked (if (%eq? goal (quote module)) "*" (import-names tree)))
         (more (if (%null? pre) EMPTY (import-names pre)))
         (names (if (or (%eq? asked "*") (%eq? more "*")) "*" (%symcat asked more)))
         (ready (js-ready parser names))
         ;; Like qc/qx/js-main.qc, install the upstream shell once per realm.
         (shell (shell-install! ready))
         (r (run-prim ready))
         (args (def-data (realm-g r) (quote scriptArgs) (mkarray-in r (map utf8-text (%cdr (%sys-args)))) 5))
         (off (begin (%store IMPORT-STATE 0 (quote ())) (%store IMPORT-STATE 1 (quote ()))))
         (before (if (%null? pre) EMPTY (import-run ready parser prepath pre)))
         (phase (%store IMPORT-STATE 0 (if (%eq? goal (quote module)) (quote resolution) (quote runtime)))))
    (cond
      ((not (%eq? before EMPTY)) before)
      ((%eq? goal (quote module))
       (js-module ready (quote ()) parser (callers-of tree) path (fn () tree)))
      ((%null? pre)
       (js-script-by ready (run-program ready) parser tree path (fn () tree) (realm-sc (quote primary))))
      (else (import-run ready parser path tree)))))
(define (run-import path tree prepath pre goal) (import-scripts js-parse path tree prepath pre goal))
;; CommonJS entry and identity use the upstream module cache. The main
;; record is installed before execution, including during circular loads.
(define (node-common-run r m path)
  (begin
    (if (and (%node-mode) (%eq? path (script-abs)))
      (begin
        (js-put m (quote id) "." #f)
        (def-data (process-here r) (quote mainModule) m 7))
      0)
    (common-run r m path)))
(define (node-require r path)
  (let ((f (require-made r path)))
    (begin
      (if (%node-mode) (def-data f (quote main) (js-get (common-held) (script-abs)) 7) 0)
      f)))
(define (node-file-failed r path)
  (if (%node-mode)
    (file-error r 2 "ENOENT" "no such file or directory" "open" path)
    (file-failed r path)))
(define (run-node path)
  (let* ((ready (js-ready js-parse "*")) (r (run-prim ready)))
    (js-run-with ready (JSProgram js-parse path (run-lex (run-program ready)))
      (fn ()
        (let* ((name (script-abs)) (p (process-here r)) (args (host-words)))
          (begin
            (%store IMPORT-STATE 0 (quote runtime))
            (%store IMPORT-STATE 1 (quote ()))
            (def-data p (quote execPath) (%car args) 7)
            (js-delete (realm-g r) (quote require) #f)
            (if (%null? (file-now name)) (no-module r name) (common-exports r name))
            (quote ())))))))
(list run-node run-import node-common-run node-file-failed node-require import-uncaught import-rejections import-mod-run js-unit js-loop)
