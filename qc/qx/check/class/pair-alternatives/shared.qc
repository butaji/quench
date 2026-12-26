(define (pick n a b)
  (if (%eq n 0) (%cons a (quote count)) (%cons b (quote text))))
