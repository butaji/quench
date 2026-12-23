(define (file-remove p) (if (%lt (%sys-c "unlink" (list p)) 0) #f #t))
(define (file-rename from to) (if (%lt (%sys-c "rename" (list from to)) 0) #f #t))
(define (enter-dir p) (if (%lt (%sys-c "chdir" (list p)) 0) #f #t))
(define (file-lock p) (if (%lt (%sys-c "flock" (list (%sys-c "creat" (list p 420)) 2)) 0) #f #t))
