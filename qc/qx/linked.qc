(define (linked? f) (let ((n (%byte-len f))) (if (%lt n 4) #f (%eq? (%slice f (%sub n 4) n) ".img"))))
(define (started run) (let ((as (%cdr (%sys-args)))) (if (%null? as) (run) (if (linked? (%car as)) ((%sys-link (%car as))) (run)))))
