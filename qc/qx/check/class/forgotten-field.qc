(data (Rec2 (made mk2)) (Rec2 (a int) (b sym)))
(define (mk2 a) (let ((r (%alloc 2))) (begin (%store r 0 a) r)))
(define (main n) (match (mk2 5) ((Rec2 a b) (%symcat b "x"))))
(main 1)
