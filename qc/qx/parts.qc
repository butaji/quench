(define (items-in f d) (if (%eq? (%kind d) (quote list)) (if (%null? d) (quote ()) (%cons (f (%car d)) (items-in f (%cdr d)))) (quote ())))
(define (part-in d i) (if (%eq? (%kind d) (quote list)) (if (%null? d) d (if (= i 0) (%car d) (part-in (%cdr d) (- i 1)))) (quote ())))
(define (text-or-empty v) (if (%eq? (%kind v) (quote sym)) v ""))
(define (one-in s) (part-in (%sys-parse (text-or-empty s)) 0))
