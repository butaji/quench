(define (ended-well v) (-> (data) never) (if (%eq? v 0) (%exit 0) (ended-badly (if (error-ended? v) (%cdr v) v))))
(define (ended-shown v) (-> (data) never) (if (error-ended? v) (ended-badly (%cdr v)) (begin (%sys-out 1 (%sys-show v)) (%exit 0))))
(define (error-ended? v) (-> (data) truth) (if (%eq? (%kind v) (quote list)) (%eq? (%car v) (quote error)) #f))
(define (ended-badly v) (-> (data) never) (begin (%sys-out 2 (%symcat "qx: " (%symcat (%sys-text v) "\n"))) (%exit 1)))
