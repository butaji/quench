(define (js-args ready policy parse argv)
  (in-file argv "FILE.js|FILE.ts [module]"
    (fn (file src more)
      (let* ((asks (if (if (module-file? file) #t (if (%null? more) #f (%eq? (%car more) (quote module)))) (quote module) (quote script)))
             (made (goal-tree parse src file asks)) (goal (%car made)) (tree (%cdr made)))
        (if (failed-tree? tree) (%cons (quote error) (%symcat "Uncaught SyntaxError: " (%sys-text (%cdr tree))))
            (js-run-p ready (if (%null? policy) policy (hot-heat policy)) parse tree file goal))))))
(let ((js-start (js-ready js-parser-fn))) (let ((go (fn (policy args) (js-args js-start policy js-parser-fn args)))) (fn (start) (run-main go))))
