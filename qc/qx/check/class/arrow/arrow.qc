(fills main t)
(data Task (Task (work (-> (Point) Point))))
(define (main t) (begin (%store t 0 (Task moved)) (run (Task moved) (Point 1 2))))
(main (%alloc 1))
