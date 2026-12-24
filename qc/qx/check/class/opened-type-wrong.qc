(sig &^.part%1 (-> () int))
(define (main x) (-> (int) int) (let ((&^.part%1 (if (%lt x 0) (quote none) x))) (%add &^.part%1 1)))
(main 1)
