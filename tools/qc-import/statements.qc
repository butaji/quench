;; Empty blocks and semicolons have empty completion and no declarations.
;; Keep the first occurrence, including its role ending a directive prologue.
;; Empty also represents debugger and some TS nodes, so check the token.
(define (inert-statement? t s)
  (match s
    ((Block body) (%null? body))
    ((Empty) (tk? t SEMI))
    (else #f)))
(define (list-statement cx t top)
  (let* ((r (statement-of cx t top)) (next (%cdr r)))
    (if (and (%eq? (tkind next) (tkind t)) (not (ts? t)) (inert-statement? t (%car r)))
      (let* ((s (tsrc t)) (at (tstart next))
             (to (after-copies (src-text s) (tstart t) (tprev next) at)))
        (if (%eq to at) r (%cons (%car r) (lx-skip s to 0 to))))
      r)))
(list js-parse-whole js-parse list-statement)
