(define (mem? x xs) (cond ((%null? xs) #f) ((%eq? x (%car xs)) #t) (else (mem? x (%cdr xs)))))
(define (keep-known xs known acc)
  (if (%null? xs) acc (keep-known (%cdr xs) known (if (mem? (%car xs) known) (%cons (%car xs) acc) acc))))
(keep-known (quote (1 2 3)) (quote (2 3 4)) (quote ()))
