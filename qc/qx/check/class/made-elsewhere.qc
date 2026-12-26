(data Mixed (Mixed (term int)))
(define (glued program) (-> (int) Mixed) (Mixed (%add program 1)))
(define (unglued program) (-> (Mixed) int) (match program ((Mixed t) (%sub t 1))))
(unglued (glued 1))
