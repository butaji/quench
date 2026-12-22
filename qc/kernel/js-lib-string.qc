; js-lib-string.qc: String and String.prototype on js.qc's object model, over the shared core (qc/kernel/lib/text.qc, re.qc).

(define (install-string g)
    (let ((S (ctor g (quote String) 1 STRP (fn (this args nt)
               (let ((s (if (%null? args) EMPTY (if (if (%null? nt) (jsym? (arg args 0)) #f) (symbol-text (arg args 0)) (to-string (arg args 0))))))
                 (if (%null? nt) s (let ((o (wrap-prim s))) (begin (%store o 1 (proto-from nt STRP)) o))))))))
      (begin (defn STRP (quote toString) 0 (fn (this args nt) (this-string this)))
             (defn STRP (quote valueOf) 0 (fn (this args nt) (this-string this)))
             (defn STRP (quote charAt) 1 (fn (this args nt) (let* ((s (to-string (coercible this))) (i (to-integer (arg args 0)))) (if (if (%le 0 i) (%lt i (slen s 0)) #f) (char-at s i) EMPTY))))
             (defn STRP (quote charCodeAt) 1 (fn (this args nt) (let* ((s (to-string (coercible this))) (i (to-integer (arg args 0)))) (if (if (%le 0 i) (%lt i (slen s 0)) #f) (%symbyte s i) NOTNUM))))
             (defn STRP (quote indexOf) 1 (fn (this args nt) (str-index (to-string (coercible this)) (to-string (arg args 0)) 0)))
             (def-data STRP SYM-ITER (native (%symbytes (quote (91 83 121 109 98 111 108 46 105 116 101 114 97 116 111 114 93))) 0 (fn (this args nt) (array-iterator (mkarray (str-chars (to-string (coercible this)) 0)) (quote values)))) 5)
             (defn S (quote fromCharCode) 1 (fn (this args nt) (%symbytes (map (fn (c) (%and (to-uint32 c) 255)) args)))))))
