; words.qc: the list words shared by the mix (spec.qc, clean.qc, and facts.qc with bta.qc), and by the
; slow-code rules (slow.qc). Every loader lists it first; nothing else defines these names.
(define (nth xs i) (if (%eq i 0) (%car xs) (nth (%cdr xs) (%sub i 1))))
(define (app xs ys) (if (%null? xs) ys (%cons (%car xs) (app (%cdr xs) ys))))
(define (rev xs acc) (if (%null? xs) acc (rev (%cdr xs) (%cons (%car xs) acc))))
(define (map f xs) (if (%null? xs) (quote ()) (let ((y (f (%car xs)))) (%cons y (map f (%cdr xs))))))
(define (assoc-name x env) (if (%null? env) 0 (if (%eq? (%car (%car env)) x) (%car env) (assoc-name x (%cdr env)))))
(define (op-head? h) (if (%eq? (%kind h) (quote sym)) (%eq (%symbyte h 0) 37) 0))
