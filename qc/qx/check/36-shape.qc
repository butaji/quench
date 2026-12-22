; ---- shape: the manifesto's limits on every QC file (qc/qx/shape.qc, one job per file) ----
; Three laws, each the list of its breaches: a file over 500 lines, a top-level form over 40, a form
; of cyclomatic complexity over 10. A file shape.qc can't read is a breach of all three.
(define (qc-files) (keep (fn (f) (suffix? (quote .qc) f)) (map tfrom (split-lines (bytes (%car (run-jobs (list (list (quote find) (quote qc) (quote -name) (quote *.qc))))))))))
(define (split-lines bs)
  (let loop ((bs bs) (cur (quote ())) (acc (quote ())))
    (if (%null? bs) (rev-onto (if (%null? cur) acc (%cons (rev-onto cur (quote ())) acc)) (quote ()))
        (if (= (%car bs) 10) (loop (%cdr bs) (quote ()) (%cons (rev-onto cur (quote ())) acc)) (loop (%cdr bs) (%cons (%car bs) cur) acc)))))
(define (shape-laws)
  (let ((files (qc-files)))
    (let ((rs (run-all (map (fn (f) (list (qx) (quote qc) (quote qc/qx/shape.qc) f)) files))))
      (let ((lines (append-all (map (fn (i) (let ((r (num-nth rs i)))
                                              (if (= (num-nth r 0) 0) (map tfrom (split-lines (bytes (num-nth r 2))))
                                                  (list (%symcat (num-nth files i) (quote ": unreadable lines > 500 lines > 40 complexity"))))))
                                    (range 0 (len files))))))
        (map (fn (k) (let ((bad (keep (fn (l) (has-text? (num-nth k 1) l)) lines)))
                       (list (num-nth k 0) (if (%null? bad) #t (cat (list (itos (len bad)) (quote " breaches, e.g. ") (%sys-show (take bad 3))))))))
             (list (list (quote shape-file-500) (quote " lines > 500")) (list (quote shape-form-40) (quote " lines > 40"))
                   (list (quote shape-complexity-10) (quote complexity))))))))
