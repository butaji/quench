(define (js-args ready policy parse engine argv)
  (if (packed?) (js-packed ready policy parse engine argv)
      (in-file argv "FILE.js|FILE.ts [module]"
        (fn (file src more)
          (let* ((made (goal-tree parse src file (if (if (module-file? file) #t (if (%null? more) #f (%eq? (%car more) (quote module)))) (quote module) (quote script)))) (goal (%car made)) (tree (%cdr made)))
            (if (failed-tree? tree) (%cons (quote error) (%symcat "Uncaught SyntaxError: " (%symcat file (%symcat ": " (%sys-text (%cdr tree))))))
                (js-started ready policy parse engine tree file goal)))))))
(define (js-started ready policy parse engine tree file goal)
  (js-run-p (engine-in ready (fn () (engine (heat-by policy "+")))) (heat-by policy "") parse tree file goal))
(define (js-packed ready policy parse engine argv)
  (let* ((file (if (pair? argv) (%car argv) "-")) (src (if (%eq (%symbyte file 0) 45) (quote ()) (%sys-read file))))
    (if (if (%null? src) #t (if (says-node? src) #t (node-told?))) ASKS-NODE
        (let* ((as (if (module-file? file) (quote module) (quote script))) (first (parse src file (Again (Unaided as))))
               (module? (if (failed-tree? first) (if (ts-file? file) (if (%eq? as (quote script)) (not (%eq? (%cdr first) ASKS-NODE)) #f) #f) #f))
               (goal (if module? (quote module) as)) (tree (if module? (parse src file (Again (Unaided (quote module)))) first)))
          (if (failed-tree? tree) ASKS-NODE (js-started ready policy parse engine tree file goal))))))
(define (says-node? src) (-> (sym) truth) (any? (fn (w) (%le 0 (%find src w 0))) (quote ("require(" "module.exports" "import(" "Buffer" "process.exit" "process.on"))))
(define (node-told?) (-> () truth)
  (let ((given (%sys-env "NODE_OPTIONS")))
    (if (if (%null? given) #f (any? (fn (w) (not (if (%eq? w "") #t (if (starts? "--max-old-space-size=" w) #t (%eq? w "--use-openssl-ca"))))) (tsplit given " "))) #t
        (any? (fn (n) (not (%null? (%sys-env n)))) (quote ("QUENCH_WORKER_FD" "QUENCH_MISSING" "NODE_V8_COVERAGE"))))))

(let ((js-start (js-ready js-parser-fn)) (js-engine wasm-engine-fn)) (let ((go (fn (policy args) (js-args js-start policy js-parser-fn js-engine args)))) (fn (start) (run-main go))))
