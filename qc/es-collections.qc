; es-collections.qc: old-core Iterator protocol primitives (unbuilt; Set, Map, WeakMap, WeakSet, WeakRef and FinalizationRegistry
; now live in qc/kernel/js-lib-collections.qc, DisposableStack and AsyncDisposableStack in js-lib-dispose.qc).

(define ES-WM-KEY (table))
(define ES-WS-KEY (table))
(define ES-CURSORS-KEY (table))
(define ES-SET-ITER-KEY (table))
(define ES-MAP-ITER-KEY (table))

; ---- Branding, descriptor & validation helpers ----

(define (es-slot this key msg) (get (es-require-slot this key msg) key))
(define (es-req-coll this key name) (es-slot this key (.. "Method " name ".prototype called on incompatible receiver")))
(define (es-require-obj v msg) (if (es-object-or-fn? v) v (es-throw-type-error msg)))
(define (es-require-fn v msg) (if (es-fn? v) v (es-throw-type-error msg)))

(define (es-registered-sym? v)
  (let ((reg (get ES-R "sym-reg")))
    (if (es-nil? reg) #f
        (let ((d (get v ES-SYM-DESC)))
          (and (es-str? d) (= (get reg d) v))))))

(define (es-weak-key? v) (or (es-object-or-fn? v) (and (es-sym? v) (not (es-registered-sym? v)))))
(define (es-require-weak-key v) (if (es-weak-key? v) v (es-throw-type-error "Invalid value used as weak key")))

(define (es-def-sym-method proto sym disp-name fn-code length)
  (let ((f (es-fn-wrap-native fn-code disp-name length)))
    (rawset f ES-IS-CTOR #f) (es-def-data-desc proto sym f #t #f #t)))

; ---- Iterator protocol primitives (the old Map and Set code uses them) ----

(define (es-iter-result val done)
  (let ((r (es-obj-new))) (rawset r "value" val) (rawset r "done" done) r))

(define (es-iter-get-next it) (es-obj-get it "next"))

(define (es-iter-step it next-fn)
  (es-require-fn next-fn "next is not a function")
  (es-require-obj (es-fn-call next-fn it (es-args-0)) "Iterator result is not an object"))

(define (es-iter-close it)
  (let ((ret (es-obj-get it "return")))
    (if (es-nullish? ret) ES-UNDEF
        (do (es-require-fn ret "return is not a function")
            (es-require-obj (es-fn-call ret it (es-args-0)) "iterator return result is not an object")))))

(define (es-install-coll-iter-proto iter-proto key tag)
  (let ((proto (es-obj-new-proto iter-proto)))
    (es-def-ro-tag proto tag)
    (es-def-method-nc proto "next"
      (fn (this args)
        (let ((st (es-slot this key (.. "Method " tag ".prototype.next called on incompatible receiver"))))
          (if (get st "done") (es-iter-result ES-UNDEF #t)
              (let ((i (get st "i"))
                    (items (get st "items")))
                (if (>= i (es-arr-len items))
                    (do (rawset st "done" #t) (es-iter-result ES-UNDEF #t))
                    (do (rawset st "i" (+ i 1))
                        (es-iter-result ((get st "map") (es-arg items i)) #f))))))) 0)
    proto))

(define (es-make-coll-iter proto key items map-fn)
  (let ((o (es-obj-new-proto proto)))
    (rawset o key (record "i" 0 "done" #f "items" items "map" map-fn))
    o))

(define (es-def-coll-iter proto mname iter-proto iter-key slot-key cname proj)
  (es-def-method-nc proto mname
    (fn (this args) (es-make-coll-iter iter-proto iter-key (es-req-coll this slot-key cname) proj)) 0))

(define (es-open-iterable init)
  (cond ((es-nullish? init) (es-throw-type-error "value is not iterable"))
        ((es-str? init) (es-make-arr-iter (es-str-to-arr init 0 (js-str-len init) (es-arr-new))))
        (else
         (let ((it-fn (es-obj-get init (es-well-known-sym "iterator"))))
           (es-require-fn it-fn "value is not iterable")
           (es-require-obj (es-fn-call it-fn init (es-args-0)) "iterator is not an object")))))

; ---- Iterator consuming & lazy helpers ----

; ---- Installer ----

(define (es-install-collections global obj-proto)
  (let ((sym-iter (es-well-known-sym "iterator"))
        (sym-tag (es-well-known-sym "toStringTag")))

    ; ---- Set & WeakSet ----
    (let ((set-proto (es-install-set-proto global obj-proto "Set" ES-SET-KEY #f))
          (set-iter-proto (es-install-coll-iter-proto (get ES-R "Iterator.prototype") ES-SET-ITER-KEY "Set Iterator")))
      (let ((sv (es-def-coll-iter set-proto "values" set-iter-proto ES-SET-ITER-KEY ES-SET-KEY "Set" (fn (v) v))))
        (es-def-non-enum set-proto "keys" sv)
        (es-def-non-enum set-proto sym-iter sv))
      (es-def-coll-iter set-proto "entries" set-iter-proto ES-SET-ITER-KEY ES-SET-KEY "Set" (fn (v) (es-args-2 v v)))
      (es-def-coll-method set-proto "clear" 0 ES-SET-KEY "Set" (fn (this items args) (rawset items "length" 0) ES-UNDEF))
      (es-def-coll-method set-proto "forEach" 1 ES-SET-KEY "Set"
        (fn (this items args)
          (let ((cb (es-require-fn (es-arg args 0) "callback is not a function")))
            (es-coll-foreach this items cb (es-arg args 1) (fn (v s) (es-args-3 v v s))))))
      (es-def-set-op set-proto "union" (fn (this ai rec)
        (let ((kp (es-set-open-keys rec)))
          (let ((out (es-set-copy-new ai)))
            (es-set-drain-keys kp (fn (v) (es-set-add-val out v))) (es-set-make set-proto out)))))
      (es-def-set-op set-proto "intersection" (fn (this ai rec)
        (let ((out (es-arr-new)))
          (if (<= (es-arr-len ai) (get rec "size"))
              (es-set-all-live this ai (fn (v) (when (es-set-rec-has rec v) (es-set-add-val out v)) #t))
              (es-set-drain-keys (es-set-open-keys rec) (fn (v) (when (es-arr-includes ai v 0 (es-arr-len ai)) (es-set-add-val out v)))))
          (es-set-make set-proto out))))
      (es-def-set-op set-proto "difference" (fn (this ai rec)
        (if (<= (es-arr-len ai) (get rec "size"))
            (let ((snap (es-set-copy-new ai))
                  (out (es-arr-new)))
              (es-set-each-this snap (fn (v) (unless (es-set-rec-has rec v) (es-set-add-val out v)))) (es-set-make set-proto out))
            (let ((kp (es-set-open-keys rec)))
              (let ((out (es-set-copy-new ai)))
                (es-set-drain-keys kp (fn (v) (es-set-remove-val out v))) (es-set-make set-proto out))))))
      (es-def-set-op set-proto "symmetricDifference" (fn (this ai rec)
        (let ((kp (es-set-open-keys rec)))
          (let ((out (es-set-copy-new ai)))
            (es-set-drain-keys kp (fn (v)
              (if (es-arr-includes ai v 0 (es-arr-len ai)) (es-set-remove-val out v)
                  (unless (es-arr-includes out v 0 (es-arr-len out)) (es-set-add-val out v)))))
            (es-set-make set-proto out)))))
      (es-def-set-op set-proto "isSubsetOf" (fn (this ai rec)
        (and (<= (es-arr-len ai) (get rec "size")) (es-set-all-live this ai (fn (v) (es-set-rec-has rec v))))))
      (es-def-set-op set-proto "isSupersetOf" (fn (this ai rec)
        (and (>= (es-arr-len ai) (get rec "size")) (es-set-all-keys (es-set-open-keys rec) (fn (v) (es-arr-includes ai v 0 (es-arr-len ai)))))))
      (es-def-set-op set-proto "isDisjointFrom" (fn (this ai rec)
        (if (<= (es-arr-len ai) (get rec "size"))
            (es-set-all-live this ai (fn (v) (not (es-set-rec-has rec v))))
            (es-set-all-keys (es-set-open-keys rec) (fn (v) (not (es-arr-includes ai v 0 (es-arr-len ai))))))))
      (es-def-getter-ne set-proto "size" (fn (this args) (es-arr-len (es-req-coll this ES-SET-KEY "Set"))))
      (es-def-species (get global "Set")))
    (es-install-set-proto global obj-proto "WeakSet" ES-WS-KEY #t)

    ; ---- Map & WeakMap ----
    (let ((map-proto (es-install-map-proto global obj-proto "Map" ES-MAP-KEY #f))
          (map-iter-proto (es-install-coll-iter-proto (get ES-R "Iterator.prototype") ES-MAP-ITER-KEY "Map Iterator")))
      (let ((me (es-def-coll-iter map-proto "entries" map-iter-proto ES-MAP-ITER-KEY ES-MAP-KEY "Map" (fn (p) (es-args-2 (es-arg p 0) (es-arg p 1))))))
        (es-def-non-enum map-proto sym-iter me))
      (es-def-coll-iter map-proto "keys" map-iter-proto ES-MAP-ITER-KEY ES-MAP-KEY "Map" (fn (p) (es-arg p 0)))
      (es-def-coll-iter map-proto "values" map-iter-proto ES-MAP-ITER-KEY ES-MAP-KEY "Map" (fn (p) (es-arg p 1)))
      (es-def-coll-method map-proto "clear" 0 ES-MAP-KEY "Map" (fn (this items args) (rawset items "length" 0) ES-UNDEF))
      (es-def-coll-method map-proto "forEach" 1 ES-MAP-KEY "Map"
        (fn (this items args)
          (let ((cb (es-require-fn (es-arg args 0) "callback is not a function")))
            (es-coll-foreach this items cb (es-arg args 1) (fn (p s) (es-args-3 (es-arg p 1) (es-arg p 0) s))))))
      (es-def-getter-ne map-proto "size" (fn (this args) (es-arr-len (es-req-coll this ES-MAP-KEY "Map"))))
      (let ((MapCtor (get global "Map")))
        (es-def-species MapCtor)
        (es-def-method-nc MapCtor "groupBy"
          (fn (this args)
            (let ((cb (es-require-fn (es-arg args 1) "callback is not a function"))
                  (m (es-obj-new-proto map-proto)) (m-items (es-arr-new)))
              (rawset m ES-MAP-KEY m-items)
              (let ((it (es-open-iterable (es-arg args 0))))
                (let ((nf (es-iter-get-next it)))
                  (let loop ((i 0))
                    (js-tick)
                    (let ((step (es-iter-step it nf)))
                      (if (es-to-bool (es-obj-get step "done"))
                          m
                          (let ((el (es-obj-get step "value")))
                            (let-values ((ok res) (pcall (fn () (es-fn-call cb ES-UNDEF (es-args-2 el i)))))
                              (if ok
                                  (let ((nk (if (= res 0) 0 res)))
                                    (es-arr-push (es-map-get-or-insert m-items nk (fn () (es-arr-new))) el)
                                    (loop (+ i 1)))
                                  (do (pcall (fn () (es-iter-close it))) (fail res))))))))))))
              2)))
    (es-install-map-proto global obj-proto "WeakMap" ES-WM-KEY #t))
  global)

(rawset ES-R "install-collections" es-install-collections)
