; js-lib-number.qc: Number and Number.prototype on js.qc's object model, over the shared core (qc/kernel/lib/num-text.qc).

(define (install-number g)
    (let ((N (ctor g (quote Number) 1 NUMP (fn (this args nt)
               (let ((n (if (%null? args) 0 (to-number (arg args 0))))) (if (%null? nt) n (let ((o (wrap-prim n))) (begin (%store o 1 (proto-from nt NUMP)) o))))))))
      (begin (defn NUMP (quote toString) 1 (fn (this args nt) (num-str (this-number this))))
             (defn NUMP (quote valueOf) 0 (fn (this args nt) (this-number this)))
             (def-data N (quote MAX_SAFE_INTEGER) 9007199254740991 0) (def-data N (quote MIN_SAFE_INTEGER) -9007199254740991 0)
             (def-data N (quote NaN) NOTNUM 0) (def-data N (quote POSITIVE_INFINITY) POSINF 0) (def-data N (quote NEGATIVE_INFINITY) NINF 0)
             (defn N (quote isNaN) 1 (fn (this args nt) (bool (nan? (arg args 0)))))
             (defn N (quote isInteger) 1 (fn (this args nt) (let ((v (arg args 0))) (bool (if (int? v) #t (if (flt? v) (if (nan? v) #f (if (%feq v POSINF) #f (if (%feq v NINF) #f (%feq (%ffloor v) v)))) #f)))))))))
