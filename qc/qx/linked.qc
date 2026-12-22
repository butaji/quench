(define (linked? f) (let ((n (%byte-len f))) (if (%lt n 4) #f (%eq? (%slice f (%sub n 4) n) ".img"))))
(define (started run) (let ((f (%car (%cdr (%sys-args))))) (if (linked? f) ((%sys-link f)) (run))))
