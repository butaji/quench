(let ((node-start (node-booted (js-ready js-parser-fn) js-parser-fn)))
  (fn (start) (let* ((all (%sys-args)) (args (program-args all))) (ran (asked-in all (if (pair? args) (%cdr args) args) (fn (policy args) (node-main node-start (if (%null? policy) policy (hot-heat policy)) js-parser-fn)))))))
