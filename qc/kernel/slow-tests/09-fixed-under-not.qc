(after openings/search.qc)
(define (consonant-count cs n)
  (if (%null? cs) n
      (consonant-count (%cdr cs) (if (not (mem? (%car cs) (quote (a e i o u)))) (%add n 1) n))))
(consonant-count (quote (a b c)) 0)
