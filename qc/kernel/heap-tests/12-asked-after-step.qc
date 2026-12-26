(sig gc-st (-> (int) int))
(define (asked n got)
  (if (%eq n 0)
    got
    (let ((was (gc-st S-GCS))) (begin (heap-full!) (asked (%sub n 1) (if (%lt was (gc-st S-GCS)) (%add got 1) got))))))
(define (main)
  (let* ((before (asked 5 0)) (step (heap-apart (fn () (churn-by 6000 100)))) (after (asked 5 0))) (list before after)))
(main)
