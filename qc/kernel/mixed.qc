;; What mix's last step made. Only mix-calls.qc makes one, and only image.qc, the way into the printer, opens it: a
;; program
;; that was not mixed is not of this type, so it doesn't get to the printer (qx show sealed). Between the two it can
;; stand
;; in a file: its text under a seal of that text, and what doesn't fit its seal is no mix's result.
(data Mixed (Mixed (term data)))
(define (mixed-text m) (-> (Mixed) str)
  (match m ((Mixed t) (let ((s (%sys-show t))) (%symcat (seal-of s) (%symcat " " s))))))
(define (seal-of s) (-> (str) str) (%sys-show (%hash s)))
(define (mixed-in s) (-> (str) Mixed)
  (let* ((end (%find s " " 0)) (body (%slice s (%add end 1) (%byte-len s))))
    (if (if (%lt 0 end) (%eq? (%slice s 0 end) (seal-of body)) #f)
      (Mixed (kid (%sys-parse body) 0))
      (fail (quote not-from-mix)))))
