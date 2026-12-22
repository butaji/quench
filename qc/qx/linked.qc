(define (linked-program)
  (let ((as (%cdr (%sys-args))))
    (if (%null? as) "" (let ((n (%byte-len (%car as)))) (if (%lt n 4) "" (if (%eq? (%slice (%car as) (%sub n 4) n) ".img") (%car as) ""))))))
(define (run-linked p) (let ((r ((%sys-link p)))) (if (%eq? (%kind r) (quote list)) (%cons (quote error) (%sys-text (%cdr r))) (%sys-text r))))
