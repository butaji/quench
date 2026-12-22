; js-lib-function.qc: Function and Function.prototype on js.qc's object model. The methods are builtin rows
; (bi NAME LENGTH THIS ARGS ALGO, js-lib.qc); bound functions (BoundFunctionCreate) and %ThrowTypeError% live here too.
(define (install-function g)
  (let ((F (ctor g (quote Function) 1 FUNCP (fn (this args nt) (dynamic-function args "function")))))
    (begin
      (def-data FUNCP (quote length) 0 4) (def-data FUNCP (quote name) EMPTY 4)
      (def-data GENFUNCP SYM-TOSTRINGTAG (quote GeneratorFunction) 4)
      (def-builtins FUNCP (function-proto-rows))
      (let ((thrower (make-throw-type-error)))
        (begin (def-accessor FUNCP (quote caller) thrower thrower 4)
               (def-accessor FUNCP (quote arguments) thrower thrower 4)))
      (def-data FUNCP SYM-HASINST (native "[Symbol.hasInstance]" 1 (bi-run (quote any) (quote (any)) (fn (t v) (bool (ordinary-has-instance t v))))) 0)
      F)))

; Function.prototype's method rows: call and bind take the rest of the arguments raw; apply takes an array-like
(define (function-proto-rows)
  (list (bi "call" 1 (quote any) (quote (any rest)) (fn (t this-arg xs) (js-call t this-arg xs)))
        (bi "apply" 2 (quote any) (quote (any any)) (fn (t this-arg arr) (js-call t this-arg (array-like-list arr))))
        (bi "bind" 1 (quote any) (quote (any rest)) (fn (t this-arg xs) (bind-fn t this-arg xs)))
        (bi "toString" 0 (quote any) (quote ()) (fn (t) (if (callable? t) (native-source t) (throw-type (quote not-a-function)))))))

; a builtin's source text: NativeFunction syntax, "function NAME() { [native code] }", NAME its own name when it is an identifier (else empty)
(define (native-source f)
  (let ((n (js-get f (quote name))))
    (%symcat (%symcat "function " (if (str? n) (if (ident-text? n 0) n EMPTY) EMPTY)) "() { [native code] }")))
(define (ident-text? s i)
  (if (%lt (%symbyte s i) 0) #t (if (ident-byte? (%symbyte s i) (%eq? i 0)) (ident-text? s (%add i 1)) #f)))
(define (ident-byte? c first)
  (cond ((%eq? c 36) #t) ((%eq? c 95) #t)
        ((if (%lt c 65) #f (%lt c 91)) #t)
        ((if (%lt c 97) #f (%lt c 123)) #t)
        (else (if first #f (if (%lt c 48) #f (%lt c 58))))))

; %ThrowTypeError%: one frozen function of length 0 and name "" that always throws; the restricted
; caller and arguments accessors of Function.prototype are it, as both getter and setter
(define (make-throw-type-error)
  (let ((t (native EMPTY 0 (fn (this args nt) (throw-type (quote restricted-function-property))))))
    (begin (def-data t (quote length) 0 0) (def-data t (quote name) EMPTY 0)
           (prevent-extensions t)
           t)))

(define (array-like-list v) (if (nullish? v) (quote ()) (if (obj? v) (arr-list v) (throw-type (quote apply-args-not-object)))))

; a bound function (BoundFunctionCreate): its run answers BOUND-TARGET with the target; kind bound, or bctor when the target constructs
(define (bind-fn f this args)
  (if (not (callable? f)) (throw-type (quote bind-of-non-function))
      (let* ((self (box (quote ())))
             (b (mkfn (if (constructor? f) (quote bctor) (quote bound))
                      (fn (t2 as nt)
                        (cond ((%eq? nt BOUND-TARGET) f)
                              ((%null? nt) (js-call f this (app args as)))
                              (else (js-construct f (app args as) (if (%eq? nt (%load self 0)) f nt)))))
                      EMPTY 0)))
        (begin (%store self 0 b) (set-proto b (get-proto f))
               (let ((l (if (has-own? f (quote length)) (js-get f (quote length)) 0)))
                 (def-data b (quote length) (bound-length l (len args)) 4))
               (let ((n (js-get f (quote name)))) (def-data b (quote name) (%symcat (%symbytes (quote (98 111 117 110 100 32))) (if (str? n) n EMPTY)) 4))
               b))))
; the bound length (SetFunctionLength step): max(ToIntegerOrInfinity(length) - argc, 0), never -0
(define (bound-length l n)
  (if (not (num? l)) 0
      (let ((i (to-integer l)))
        (cond ((int? i) (if (%lt i n) 0 (%sub i n)))
              ((%feq i POSINF) i)
              ((%feq i NINF) 0)
              (else (let ((m (js-sub-num i n))) (if (js-lt m 1) 0 m)))))))
