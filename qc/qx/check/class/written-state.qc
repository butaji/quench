(data (Point state) (Point (x int) (y int)))
(define (moved p) (match p ((Point x _) (begin (%store p 0 (%add x 1)) p))))
(define (main n) (match (moved (Point n n)) ((Point x _) x)))
(main 1)
