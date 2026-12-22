(define (vowel? c) (case c ((a e i o u) #t) (else #f)))
(define (vowel-count cs n)
  (if (%null? cs) n (vowel-count (%cdr cs) (if (vowel? (%car cs)) (%add n 1) n))))
(vowel-count (quote (a b e)) 0)
