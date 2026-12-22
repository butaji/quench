; file.qc: (unfold-file IN OUT) reads the first KQ term of file IN, unfolds it, and writes the result to OUT as
; text that qx kq-run reads back (%sys-show). Run with a one-line wrapper file that calls it:
;   qx kq-surf qc/kernel/lib/table.qc qc/kernel/unfold.qc qc/kernel/unfold-tests/file.qc WRAPPER.qc
(define (unfold-file in out)
  (%sys-write out (%sys-show (unfold (%car (%sys-parse (%sys-read in)))))))
