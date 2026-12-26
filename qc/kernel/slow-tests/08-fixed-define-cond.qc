(define KEYWORDS (quote (if define lambda let)))
(define (count-kw xs n)
  (cond ((%null? xs) n) ((mem? (%car xs) KEYWORDS) (count-kw (%cdr xs) (%add n 1))) (else (count-kw (%cdr xs) n))))
(count-kw (quote (if x let)) 0)
