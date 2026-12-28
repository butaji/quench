(define (op-head? h) (all h) (-> (h) (or bool (lits 0))) (starts-code? h 37))
(define (starts-code? h c) (all a) (-> (a int) truth) (if (%eq? (%kind h) (quote sym)) (%eq (%symbyte h 0) c) 0))
(define (atom? t) (-> (Term) truth) (if (pair? t) (%eq? (%car t) (quote quote)) 1))
(define (fn-term? e) (if (pair? e) (%eq? (%car e) (quote fn)) #f))
(define (any-bind-val? p bs) (if (pair? bs) (if (p (cadr (%car bs))) #t (any-bind-val? p (%cdr bs))) #f))
(define (fold-bind f b s) (all s) (-> ((-> (rterm s) s) rbind s) s) (f (cadr b) (f (%car b) s)))
(define (fold-term f s t)
  (all s)
  (-> ((-> (rterm s) s) s rnode) s)
  (let ((h (%car t)))
    (cond
      ((%eq? h (quote quote)) s)
      ((%eq? h (quote let))
       (f (caddr t)
         (let loop ((bs (cadr t)) (acc s)) (if (%null? bs) acc (loop (%cdr bs) (fold-bind f (%car bs) acc))))))
      ((%eq? h (quote fn)) (f (caddr t) (fold f s (cadr t))))
      (else (fold f s t)))))
(define (writes-slot? h) (case h ((%store %slot!) #t) (else #f)))
(define (says-name? x t)
  (let ((k (%kind t)))
    (if (%eq? k (quote list))
      (if (%eq? (%car t) (quote quote)) #f (if (says-name? x (%car t)) #t (says-name? x (%cdr t))))
      (if (%eq? k (quote sym)) (%eq? t x) #f))))
(define (rare-name? s) (-> (sym) truth)
  (case s
    ((kind-other global-far method-miss method-seek method-any arith-rare float-slow cmp-rare sh-demote-slow!
       field-uncast field-uncast-to takes-new? method-own field-seek field-missing field-settle field-seen index-loop
       index-miss index-slow set-index-loop set-index-far field-put field-to-rest global-any lib-assert lib-sqrt
       sqrt-slow call-many call-desc for-bound math-rare bit-rare int32-rare num-up-any private-get-rare
       private-set-rare call-odd ty-elem-rare ty-put-rare get-rare put-rare elem-hole elem-get-any rare-get rare-put
       kind-met)
     #t)
    (else #f)))
