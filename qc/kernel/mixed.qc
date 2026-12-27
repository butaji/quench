;; What mix's last step made. Only mix-calls.qc makes one, and only image.qc, the way into the printer, opens it: a
;; program
;; that was not mixed is not of this type, so it doesn't get to the printer (qx show sealed). Between the two it can
;; stand
;; in a file: its text under a seal of that text, and what doesn't fit its seal is no mix's result.
(data TypeOf (TypeOf (name sym) (type sym) (mask int) (least int) (most int)))
(data Mixed (Mixed (open int) (term Term) (types (seq TypeOf))))
(define (mixed-text m) (-> (Mixed) str)
  (match m
    ((Mixed open t types)
     (let ((s (%sys-show (list open t (constant (map type-row types)))))) (%symcat (seal-of s) (%symcat " " s))))))
(define (seal-of s) (-> (str) str) (%sys-show (%hash s)))
(define (mixed-in s) (-> (str) Mixed)
  (let* ((end (%find s " " 0)) (body (%slice s (%add end 1) (%byte-len s))))
    (if (if (%lt 0 end) (%eq? (%slice s 0 end) (seal-of body)) #f)
      (let ((program (kid (%sys-parse body) 0)))
        (Mixed (int-in (kid program 0)) (kid program 1) (types-read (all-kids (kid (kid program 2) 1)))))
      (fail (quote not-from-mix)))))
(define (type-row e) (-> (TypeOf) Term) (match e ((TypeOf x t k a z) (list x t k a z))))
(define (types-read es) (-> ((seq Term)) (seq TypeOf))
  (map
    (fn (e)
      (TypeOf (name-in-term (kid e 0)) (name-in-term (kid e 1)) (int-in (kid e 2)) (int-in (kid e 3))
        (int-in (kid e 4))))
    es))
(define (int-in v) (-> (Term) int) (if (int? v) v (fail (quote not-from-mix))))
