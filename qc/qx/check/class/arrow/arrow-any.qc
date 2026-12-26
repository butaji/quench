(data Task (Task (work fn)))
(define (main t) (begin (%store t 0 (Task moved)) (%sys-call 39 (%load t 0)) (run (Task moved) (Point 1 2))))
(main (%alloc 1))
