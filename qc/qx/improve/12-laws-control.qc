; ---- laws over control: if, begin, let (rows as in 10-laws.qc) ----
(define (CONTROL-LAWS)
  (quote ((begin-one (begin ?e) ?e any)
          (if-bool (if ?c #t #f) ?c bool-c)
          (if-not (if (not ?c) ?a ?b) (if ?c ?b ?a) any))))
