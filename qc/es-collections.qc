; es-collections.qc: old-core DisposableStack and AsyncDisposableStack (unbuilt; Iterator, Set, Map,
; WeakMap, WeakSet, WeakRef and FinalizationRegistry now live in qc/kernel/js-lib-collections.qc; Iterator in js-lib-iterator.qc).

(define ES-WM-KEY (table))
(define ES-WS-KEY (table))
(define ES-CURSORS-KEY (table))
(define ES-DISP-SYNC-KEY (table))
(define ES-DISP-ASYNC-KEY (table))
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

; ---- DisposableStack, AsyncDisposableStack & FinalizationRegistry helpers ----

(define (es-make-supp-err global err suppressed)
  (let ((sc (get global "SuppressedError")))
    (if (es-fn? sc) (es-new sc (es-args-3 err suppressed "An error was suppressed during disposal.")) err)))

(define (es-disp-acc global has-err err next) (if has-err (es-make-supp-err global next err) next))

(define (es-disp-run-sync stack i has-err err global)
  (let loop ((j i) (he has-err) (er err))
    (js-tick)
    (if (< j 0) (if he (fail (es-err-wrap er)) ES-UNDEF)
        (let-values ((ok res) (pcall (get (es-arg stack j) "fn")))
          (if ok (loop (- j 1) he er) (loop (- j 1) #t (es-disp-acc global he er (es-normalize-err res))))))))

(define (es-disp-run-async stack i has-err err needs-await awaited global prom-ctor resolve reject)
  (js-tick)
  (if (< i 0)
      (let ((settle (fn () (es-fn-call (if has-err reject resolve) ES-UNDEF (es-args-1 (if has-err err ES-UNDEF))))))
        (if (and needs-await (not awaited))
            (let ((p (es-fn-call (es-obj-get prom-ctor "resolve") prom-ctor (es-args-1 ES-UNDEF))))
              (es-fn-call (es-obj-get p "then") p
                (es-args-2
                  (es-fn-wrap-native (fn (t a) (settle) ES-UNDEF) "" 1)
                  (es-fn-wrap-native (fn (t a) (settle) ES-UNDEF) "" 1))))
            (settle)))
      (let ((entry (es-arg stack i)))
        (if (get entry "nullish")
            (es-disp-run-async stack (- i 1) has-err err #t awaited global prom-ctor resolve reject)
            (let-values ((ok res) (pcall (get entry "fn")))
              (cond ((not ok)
                     (es-disp-run-async stack (- i 1) #t (es-disp-acc global has-err err (es-normalize-err res)) needs-await awaited global prom-ctor resolve reject))
                    ; A synchronous fallback dispose method ignores its return value.
                    ((not (get entry "async"))
                     (es-disp-run-async stack (- i 1) has-err err needs-await awaited global prom-ctor resolve reject))
                    (else
                     (let ((p (es-fn-call (es-obj-get prom-ctor "resolve") prom-ctor (es-args-1 res))))
                       (es-fn-call (es-obj-get p "then") p
                         (es-args-2
                           (es-fn-wrap-native (fn (t a) (es-disp-run-async stack (- i 1) has-err err needs-await #t global prom-ctor resolve reject) ES-UNDEF) "" 1)
                           (es-fn-wrap-native (fn (t a) (es-disp-run-async stack (- i 1) #t (es-disp-acc global has-err err (es-arg a 0)) needs-await #t global prom-ctor resolve reject) ES-UNDEF) "" 1)))))))))))

(define (es-disp-entry fn async?)
  (record "fn" fn "async" async?))

(define (es-disp-get-method val async?)
  (let ((am (if async? (es-obj-get val (es-well-known-sym "asyncDispose")) ES-UNDEF)))
    (if (not (es-nullish? am))
        (list (es-require-fn am "Symbol.asyncDispose is not a function") #t)
        (let ((sm (es-obj-get val (es-well-known-sym "dispose"))))
          (if (es-nullish? sm)
              (es-throw-type-error (if async? "Object is not async disposable" "Object is not disposable"))
              (list (es-require-fn sm "Symbol.dispose is not a function") #f))))))

(define (es-require-live-disp this key name)
  (let ((st (es-req-coll this key name)))
    (when (get st "disposed") (es-throw-ref-error (.. name " has already been disposed")))
    st))

(define (es-disp-push this key name val has-val? cb-arg async?)
  (let ((st (es-require-live-disp this key name))
        (cb (es-require-fn cb-arg "onDispose must be callable")))
    (es-arr-push (get st "stack")
      (es-disp-entry (fn () (es-fn-call cb ES-UNDEF (if has-val? (es-args-1 val) (es-args-0)))) async?))
    (if has-val? val ES-UNDEF)))

(define (es-install-disp-stack global obj-proto name key async?)
  (let ((proto (es-obj-new-proto obj-proto))
        (disp-name (if async? "disposeAsync" "dispose"))
        (disp-sym (es-well-known-sym (if async? "asyncDispose" "dispose"))))
    (es-def-ro-tag proto name)
    (es-def-getter-ne proto "disposed" (fn (this args) (get (es-req-coll this key name) "disposed")))
    (es-def-method-nc proto "use"
      (fn (this args)
        (let ((st (es-require-live-disp this key name)) (val (es-arg args 0)))
          (if (es-nullish? val)
              (do (when async? (es-arr-push (get st "stack") (record "nullish" #t))) val)
              (do (es-require-obj val "Disposable resource must be an object")
                  (let ((em (es-disp-get-method val async?)))
                    (es-arr-push (get st "stack")
                      (es-disp-entry (fn () (es-fn-call (get em 1) val (es-args-0))) (get em 2))))
                  val)))) 1)
    (es-def-method-nc proto "adopt" (fn (this args) (es-disp-push this key name (es-arg args 0) #t (es-arg args 1) async?)) 2)
    (es-def-method-nc proto "defer" (fn (this args) (es-disp-push this key name ES-UNDEF #f (es-arg args 0) async?)) 1)
    (es-def-method-nc proto "move"
      (fn (this args)
        (let ((st (es-require-live-disp this key name))
              (ns (record "stack" (get st "stack") "disposed" #f))
              (o (es-obj-new-proto proto)))
          (rawset o key ns)
          (rawset st "stack" (es-arr-new))
          (rawset st "disposed" #t)
          o)) 0)
    (let ((disp-fn
            (es-def-method-nc proto disp-name
              (fn (this args)
                (let ((drain (fn (st)
                        (let ((entries (get st "stack")))
                          (rawset st "stack" (es-arr-new)) (rawset st "disposed" #t) entries))))
                  (if async?
                      (let ((prom-ctor (get global "Promise")))
                        (let-values ((sok st) (pcall (fn () (es-req-coll this key name))))
                          (cond ((not sok) (es-fn-call (es-obj-get prom-ctor "reject") prom-ctor (es-args-1 (es-normalize-err st))))
                                ((get st "disposed") (es-fn-call (es-obj-get prom-ctor "resolve") prom-ctor (es-args-1 ES-UNDEF)))
                                (else (let ((entries (drain st)))
                                        (es-new prom-ctor (es-args-1 (es-fn-wrap-native
                                          (fn (t a) (es-disp-run-async entries (- (es-arr-len entries) 1) #f ES-NIL #f #f global prom-ctor (es-arg a 0) (es-arg a 1)) ES-UNDEF) "" 2))))))))
                      (let ((st (es-req-coll this key name)))
                        (if (get st "disposed") ES-UNDEF
                            (let ((entries (drain st))) (es-disp-run-sync entries (- (es-arr-len entries) 1) #f ES-NIL global))))))) 0)))
      (es-def-non-enum proto disp-sym disp-fn))
    (es-def-ctor global name proto
      (fn (this args nt)
        (es-require-new nt name)
        (rawset this key (record "stack" (es-arr-new) "disposed" #f))
        this) 0)))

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
    (es-install-map-proto global obj-proto "WeakMap" ES-WM-KEY #t)

    ; ---- DisposableStack, AsyncDisposableStack ----
    (es-install-disp-stack global obj-proto "DisposableStack" ES-DISP-SYNC-KEY #f)
    (es-install-disp-stack global obj-proto "AsyncDisposableStack" ES-DISP-ASYNC-KEY #t))
  global)

(rawset ES-R "install-collections" es-install-collections)
