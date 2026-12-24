(data (Rec2 (made mk2)) (Rec2 (a int) (b sym)))
(define (mk2 a) (make-block a))
(define (main n) (match (mk2 5) ((Rec2 a b) (%symcat b "x"))))
(main 1)
