(after openings/arrow.qc)
(data Task (Task (work fn)))
(define (main t) (begin (%store t 0 (Task moved)) (%sys-run (%load t 0) 0) (run (Task moved) (Point 1 2))))
(main (fill-block 1 0))
