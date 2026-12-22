; expect: fixed-table-search (the test is (or (%eq? ...) (mem? ...)): the search of the fixed list under or)
(define (mem? x xs) (cond ((%null? xs) #f) ((%eq? x (%car xs)) #t) (else (mem? x (%cdr xs)))))
(define (scan-vowels cs n)
  (if (%null? cs) n
      (scan-vowels (%cdr cs)
                   (if (or (%eq? (%car cs) (quote y)) (mem? (%car cs) (quote (a e i o u)))) (%add n 1) n))))
(scan-vowels (quote (a y b)) 0)
