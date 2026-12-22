(define (quench-lua parse)
  (let ((argv (%cdr (%sys-args))))
    (let ((file (%car argv)) (src (%sys-read (%car argv))))
      (if (%null? src) (%cons (quote error) (%symcat "cannot open " file))
          (let ((tree (parse src file (quote script))))
            (if (if (%eq? (%kind tree) (quote list)) (%eq? (%car tree) (quote error)) #f) tree
                (lua-run-p parse tree (%cdr argv))))))))
(quench-lua lua-parser-fn)
