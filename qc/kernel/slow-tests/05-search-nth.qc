(define (nth xs i) (if (%eq? i 0) (%car xs) (nth (%cdr xs) (%sub i 1))))
(define (pick-all ks table acc)
  (if (%null? ks) acc (pick-all (%cdr ks) table (%cons (nth table (%car ks)) acc))))
(pick-all (quote (0 2)) (quote (a b c)) (quote ()))
