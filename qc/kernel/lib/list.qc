; lib/list.qc: the list words every program shares, one copy each (qx refuses a second copy of a
; function anywhere in qc/, qc/kernel/LAWS.md same-body). Lists are walked once; none of these is
; called in a loop over the same list (search-in-loop).
(define (rev-onto xs acc) (if (%null? xs) acc (rev-onto (%cdr xs) (%cons (%car xs) acc))))
(define (rev xs) (rev-onto xs (quote ())))
(define (app xs ys) (if (%null? xs) ys (%cons (%car xs) (app (%cdr xs) ys))))
(define (len xs) (if (%null? xs) 0 (%add 1 (len (%cdr xs)))))
(define (map f xs) (if (%null? xs) (quote ()) (%cons (f (%car xs)) (map f (%cdr xs)))))
(define (keep p xs) (if (%null? xs) (quote ()) (if (p (%car xs)) (%cons (%car xs) (keep p (%cdr xs))) (keep p (%cdr xs)))))
(define (zip xs ys) (if (%null? xs) (quote ()) (%cons (%cons (%car xs) (%car ys)) (zip (%cdr xs) (%cdr ys)))))
(define (last-of xs) (if (%null? (%cdr xs)) (%car xs) (last-of (%cdr xs))))
(define (butlast xs) (if (%null? (%cdr xs)) (quote ()) (%cons (%car xs) (butlast (%cdr xs)))))
(define (rest-of xs) (if (%null? xs) xs (%cdr xs)))
(define (cadr x) (%car (%cdr x)))
(define (not x) (if x #f #t))
(define (pair? x) (if (%null? x) #f (%eq? (%kind x) (quote list))))
(define (sym? x) (%eq? (%kind x) (quote sym)))
(define (mem? x xs) (if (%null? xs) #f (if (%eq? x (%car xs)) #t (mem? x (%cdr xs)))))
