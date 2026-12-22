(define (mem? x xs) (cond ((%null? xs) #f) ((%eq? x (%car xs)) #t) (else (mem? x (%cdr xs)))))
(define (vowel-count cs n)
  (if (%null? cs) n (vowel-count (%cdr cs) (if (mem? (%car cs) (quote (a e i o u))) (%add n 1) n))))
(vowel-count (quote (a b e)) 0)
