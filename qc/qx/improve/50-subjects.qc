; ---- subjects: (NAME TARGET PROGRAMS), each program the files of one surface program ----
(define (TEXT-TESTS)
  (map (fn (t) (list (quote qc/kernel/lib/text.qc) (%symcat (quote qc/kernel/lib-tests/) t)))
       (quote (20-text-base.qc 21-join-rep-case.qc 22-find-prefix-count.qc 23-split.qc 24-trim.qc 25-pad-cmp.qc 28-replace.qc 29-edge-long.qc))))
(define (SUBJECTS)
  (list (list (quote text) (quote qc/kernel/lib/text.qc) (TEXT-TESTS))))
