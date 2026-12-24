(let ((node-start (node-booted (own-scopes (js-ready js-parser-fn) unit-sc) js-parser-fn)))
  (fn (start) (let* ((all (%sys-args)) (args (program-args all))) (ran (asked-in all (if (pair? args) (%cdr args) args) (fn (policy args) (node-main node-start (hot-heat policy) js-parser-fn)))))))
