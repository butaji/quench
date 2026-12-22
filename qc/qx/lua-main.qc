(define (no-shebang s) (if (%eq? (%symbyte s 0) 35) (let ((j (%find s (%symbytes (quote (10))) 0))) (%slice s (if (%lt j 0) (%byte-len s) j) (%byte-len s))) s))
(define (quench-lua parse)
  (let* ((args (%cdr (%sys-args))) (pre (if (%eq? (%car args) "-e") (%car (%cdr args)) #f)) (argv (if pre (%cdr (%cdr args)) args)))
    (let ((file (%car argv)) (src (%sys-read (%car argv))))
      (if (%null? src) (%cons (quote error) (%symcat "cannot open " file))
          (let ((tree (parse (if pre (%symcat pre (%symcat " " (no-shebang src))) src) file (quote script))))
            (if (if (%eq? (%kind tree) (quote list)) (%eq? (%car tree) (quote error)) #f) tree
                (lua-run-p parse tree (%cdr argv))))))))
(quench-lua lua-parser-fn)
