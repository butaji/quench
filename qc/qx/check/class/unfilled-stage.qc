(data (Label (made label-new)) (Label (head sym) (tail sym)))
(define (label-new x) (-> (sym) (new Label)) (let ((v (%alloc 2))) (begin (%runs (%store (%runs v) 0 (%lift x))) v)))
(%load (label-new "value") 1)
