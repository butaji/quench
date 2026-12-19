; es-collections.qc: 100% Pure QuenchCode Set, Map, WeakMap, WeakSet,
; Iterator, DisposableStack, AsyncDisposableStack, WeakRef & FinalizationRegistry.
; Passes qc::purity::check (zero mutation primitives; pure tail recursion + rawset/rawget).

(define ES-WM-KEY (table))
(define ES-WS-KEY (table))
(define ES-WRAP-ITER-KEY (table))
(define ES-WRAP-NEXT-KEY (table))
(define ES-CURSORS-KEY (table))
(define ES-DISP-SYNC-KEY (table))
(define ES-DISP-ASYNC-KEY (table))
(define ES-WEAKREF-KEY (table))
(define ES-FINREG-KEY (table))
(define ES-SET-ITER-KEY (table))
(define ES-MAP-ITER-KEY (table))

; ---- Branding, descriptor & validation helpers ----

(define (es-slot this key msg) (rawget (es-require-slot this key msg) key))
(define (es-req-coll this key name) (es-slot this key (.. "Method " name ".prototype called on incompatible receiver")))
(define (es-require-obj v msg) (if (es-object-or-fn? v) v (es-throw-type-error msg)))
(define (es-require-fn v msg) (if (es-fn? v) v (es-throw-type-error msg)))

(define (es-registered-sym? v)
  (let ((reg (rawget ES-R "sym-reg")))
    (if (es-nil? reg) #f
        (let ((d (rawget v ES-SYM-DESC)))
          (and (es-str? d) (rawequal (rawget reg d) v))))))

(define (es-weak-key? v) (or (es-object-or-fn? v) (and (es-sym? v) (not (es-registered-sym? v)))))
(define (es-require-weak-key v) (if (es-weak-key? v) v (es-throw-type-error "Invalid value used as weak key")))

(define (es-pair ak av bk bv)
  (let ((t (table)))
    (rawset t ak av)
    (rawset t bk bv)
    t))

(define (es-def-sym-method proto sym disp-name fn-code length)
  (let ((f (es-fn-wrap-native fn-code disp-name length)))
    (rawset f ES-IS-CTOR #f)
    (es-def-data-desc proto sym f #t #f #t)))

(define (es-def-iter-ignored-accessor proto home key get-val name)
  (let ((getter (es-fn-wrap-native (fn (this args) get-val) (.. "get " name) 0))
        (setter (es-fn-wrap-native
                  (fn (this args)
                    (let ((v (es-arg args 0)))
                      (if (not (es-object-or-fn? this))
                          (es-throw-type-error (.. "Cannot set property " name " of non-object")))
                      (if (rawequal this home)
                          (es-throw-type-error (.. "Cannot set property " name " on Iterator.prototype")))
                      (if (es-nil? (es-get-own-desc this key))
                          (es-def-data-desc this key v #t #t #t)
                          (es-obj-set this key v))
                      ES-UNDEF))
                  (.. "set " name) 1)))
    (es-def-desc proto key getter setter #f #t)))

; ---- Iterator protocol & guarded helper factory ----

(define (es-iter-result val done)
  (let ((r (es-obj-new)))
    (rawset r "value" val)
    (rawset r "done" done)
    r))

(define (es-iter-get-next it) (es-obj-get it "next"))

(define (es-iter-step it next-fn)
  (es-require-fn next-fn "next is not a function")
  (es-require-obj (es-fn-call next-fn it (es-args-0)) "Iterator result is not an object"))

(define (es-iter-close it)
  (let ((ret (es-obj-get it "return")))
    (if (es-nullish? ret) ES-UNDEF
        (do (es-require-fn ret "return is not a function")
            (es-fn-call ret it (es-args-0))))))

(define (es-iter-run-guarded state thunk)
  (if (rawget state "running")
      (es-throw-type-error "Generator is already running")
      (do (rawset state "running" #t)
          (let-values ((ok res) (pcall thunk))
            (rawset state "running" #f)
            (if ok res (fail res))))))

(define (es-require-iter-cb this cb msg)
  (es-require-obj this msg)
  (if (es-fn? cb) cb (do (es-iter-close this) (es-throw-type-error msg))))

(define (es-call-or-close it cb args state)
  (let-values ((ok res) (pcall (fn () (es-fn-call cb ES-UNDEF args))))
    (if ok res
        (do (if (not (es-nil? state)) (rawset state "done" #t))
            (pcall (fn () (es-iter-close it)))
            (fail res)))))

(define (es-helper-proto)
  (let ((hp (rawget ES-R "IteratorHelper.prototype")))
    (let ((ip (if (es-nil? hp) (rawget ES-R "Iterator.prototype") hp)))
      (if (es-nil? ip) (rawget ES-R "Object.prototype") ip))))

(define (es-make-guarded-helper state step-fn close-fn)
  (rawset state "done" #f)
  (rawset state "running" #f)
  (rawset state "started" #f)
  (let ((it (es-obj-new-proto (es-helper-proto))))
    (es-def-method-nc it "next"
      (fn (st-this st-args)
        (es-iter-run-guarded state
          (fn ()
            (rawset state "started" #t)
            (if (rawget state "done") (es-iter-result ES-UNDEF #t) (step-fn state))))) 0)
    (es-def-method-nc it "return"
      (fn (st-this st-args)
        (if (rawget state "running")
            (es-throw-type-error "Generator is already running")
            (do (if (not (rawget state "done"))
                    (do (rawset state "done" #t)
                        (if (rawget state "started")
                            (do (rawset state "running" #t)
                                (let-values ((ok res) (pcall (fn () (close-fn state))))
                                  (rawset state "running" #f)
                                  (if (not ok) (fail res))))
                            (close-fn state))))
                (es-iter-result ES-UNDEF #t)))) 0)
    it))

(define (es-install-coll-iter-proto iter-proto key tag)
  (let ((proto (es-obj-new-proto iter-proto)))
    (es-def-ro-tag proto tag)
    (es-def-method-nc proto "next"
      (fn (this args)
        (let ((st (es-slot this key (.. "Method " tag ".prototype.next called on incompatible receiver"))))
          (if (rawget st "done") (es-iter-result ES-UNDEF #t)
              (let ((i (rawget st "i"))
                    (items (rawget st "items")))
                (if (>= i (es-arr-len items))
                    (do (rawset st "done" #t) (es-iter-result ES-UNDEF #t))
                    (do (rawset st "i" (+ i 1))
                        (es-iter-result ((rawget st "map") (es-arg items i)) #f))))))) 0)
    proto))

(define (es-make-coll-iter proto key items map-fn)
  (let ((st (es-pair "i" 0 "done" #f))
        (o (es-obj-new-proto proto)))
    (rawset st "items" items)
    (rawset st "map" map-fn)
    (rawset o key st)
    o))

(define (es-def-coll-iter proto mname iter-proto iter-key slot-key cname proj)
  (es-def-method-nc proto mname
    (fn (this args) (es-make-coll-iter iter-proto iter-key (es-req-coll this slot-key cname) proj)) 0))

(define (es-make-iter-wrap it next-fn)
  (let ((wp (rawget ES-R "WrapForValidIterator.prototype")))
    (let ((o (es-obj-new-proto (if (es-nil? wp) (rawget ES-R "Iterator.prototype") wp))))
      (rawset o ES-WRAP-ITER-KEY it)
      (rawset o ES-WRAP-NEXT-KEY next-fn)
      o)))

(define (es-get-iterator-flattenable obj)
  (es-require-obj obj "Iterator value is not an object")
  (let ((it-fn (es-obj-get obj (es-well-known-sym "iterator"))))
    (let ((it (if (es-nullish? it-fn) obj
                  (do (es-require-fn it-fn "value is not iterable")
                      (es-fn-call it-fn obj (es-args-0))))))
      (es-require-obj it "iterator is not an object"))))

(define (es-wrap-if-needed it)
  (let ((ip (rawget ES-R "Iterator.prototype")))
    (if (and (not (es-nil? ip)) (es-proto-has (es-get-proto it) ip))
        it
        (es-make-iter-wrap it (es-iter-get-next it)))))

(define (es-get-iterator-from-val obj)
  (cond ((es-str? obj)
         (let ((sp (rawget ES-R "String.prototype")))
           (let ((it-fn (if (es-nil? sp) ES-UNDEF (es-obj-get-recv sp (es-well-known-sym "iterator") obj))))
             (if (es-fn? it-fn)
                 (es-wrap-if-needed (es-require-obj (es-fn-call it-fn obj (es-args-0)) "iterator is not an object"))
                 (es-make-arr-iter (es-str-to-arr obj 0 (js-str-len obj) (es-arr-new)))))))
        ((not (es-object-or-fn? obj)) (es-throw-type-error "Iterator.from called on non-object"))
        (else
         (let ((it-fn (es-obj-get obj (es-well-known-sym "iterator"))))
           (if (not (es-nullish? it-fn))
               (do (es-require-fn it-fn "value is not iterable")
                   (es-wrap-if-needed (es-require-obj (es-fn-call it-fn obj (es-args-0)) "iterator is not an object")))
               (es-make-iter-wrap obj (es-iter-get-next obj)))))))

(define (es-open-iterable init)
  (cond ((es-object-or-fn? init)
         (let ((it-fn (es-obj-get init (es-well-known-sym "iterator"))))
           (es-require-fn it-fn "value is not iterable")
           (es-require-obj (es-fn-call it-fn init (es-args-0)) "iterator is not an object")))
        ((es-str? init) (es-make-arr-iter (es-str-to-arr init 0 (js-str-len init) (es-arr-new))))
        (else (es-throw-type-error "value is not iterable"))))

; ---- Live cursor & shared array deletion helpers ----

(define (es-delete-at items idx owner)
  (if (< idx 0) #f
      (do (es-arr-shift-loop items (+ idx 1) (es-arr-len items))
          (rawset items "length" (- (es-arr-len items) 1))
          (if (not (es-nil? owner)) (es-cursors-adjust owner idx))
          #t)))

(define (es-cursors-adjust-loop cs idx i n)
  (js-tick)
  (if (< i n)
      (let ((c (es-arg cs i)))
        (if (< idx (rawget c "i")) (rawset c "i" (- (rawget c "i") 1)))
        (es-cursors-adjust-loop cs idx (+ i 1) n))))

(define (es-cursors-adjust owner idx)
  (let ((cs (rawget owner ES-CURSORS-KEY)))
    (if (es-tbl? cs) (es-cursors-adjust-loop cs idx 0 (es-arr-len cs)))))

(define (es-with-cursor owner body-fn)
  (let ((ex (rawget owner ES-CURSORS-KEY))
        (cur (table)))
    (let ((cs (if (es-tbl? ex) ex
                  (let ((nc (es-arr-new))) (rawset owner ES-CURSORS-KEY nc) nc))))
      (rawset cur "i" 0)
      (es-arr-push cs cur)
      (let-values ((ok res) (pcall (fn () (body-fn cur))))
        (es-delete-at cs (es-arr-index-of cs cur 0 (es-arr-len cs)) ES-NIL)
        (if ok res (fail res))))))

; ---- ES2025 Set & Map helpers ----

(define (es-get-set-record obj)
  (es-require-obj obj "Set-like value is not an object")
  (let ((num-size (es-to-num (es-obj-get obj "size"))))
    (if (es-nan? num-size) (es-throw-type-error "Set-like size is NaN"))
    (let ((int-size (es-to-int-or-inf num-size)))
      (if (< int-size 0) (es-throw-range-error "Set-like size cannot be negative"))
      (let ((has-fn (es-require-fn (es-obj-get obj "has") "Set-like has is not a function"))
            (keys-fn (es-require-fn (es-obj-get obj "keys") "Set-like keys is not a function"))
            (rec (es-pair "set" obj "size" int-size)))
        (rawset rec "has" has-fn)
        (rawset rec "keys" keys-fn)
        rec))))

(define (es-set-open-keys rec)
  (let ((it (es-require-obj (es-fn-call (rawget rec "keys") (rawget rec "set") (es-args-0)) "keys did not return an object")))
    (es-pair "it" it "nf" (es-iter-get-next it))))

(define (es-set-rec-has rec v) (es-to-bool (es-fn-call (rawget rec "has") (rawget rec "set") (es-args-1 v))))
(define (es-set-make proto items) (let ((o (es-obj-new-proto proto))) (rawset o ES-SET-KEY items) o))

(define (es-set-add-val items v)
  (let ((nv (if (= v 0) 0 v)))
    (if (not (es-arr-includes items nv 0 (es-arr-len items))) (es-arr-push items nv))
    items))

(define (es-set-remove-val items v)
  (es-delete-at items (es-arr-index-of items v 0 (es-arr-len items)) ES-NIL))

(define (es-set-copy dst src i n)
  (js-tick)
  (if (< i n) (do (es-set-add-val dst (es-arg src i)) (es-set-copy dst src (+ i 1) n)) dst))

(define (es-set-copy-new ai) (es-set-copy (es-arr-new) ai 0 (es-arr-len ai)))

(define (es-set-drain-keys kp on-val)
  (js-tick)
  (let ((step (es-iter-step (rawget kp "it") (rawget kp "nf"))))
    (if (es-to-bool (es-obj-get step "done")) ES-UNDEF
        (do (on-val (es-obj-get step "value")) (es-set-drain-keys kp on-val)))))

(define (es-set-each-this ai i n on-val)
  (js-tick)
  (if (< i n) (do (on-val (es-arg ai i)) (es-set-each-this ai (+ i 1) n on-val))))

(define (es-set-all-keys kp pred)
  (js-tick)
  (let ((step (es-iter-step (rawget kp "it") (rawget kp "nf"))))
    (cond ((es-to-bool (es-obj-get step "done")) #t)
          ((not (pred (es-obj-get step "value"))) (do (es-iter-close (rawget kp "it")) #f))
          (else (es-set-all-keys kp pred)))))

(define (es-set-all-live-loop items cur pred)
  (js-tick)
  (let ((i (rawget cur "i")))
    (if (>= i (es-arr-len items)) #t
        (do (rawset cur "i" (+ i 1))
            (if (pred (es-arg items i)) (es-set-all-live-loop items cur pred) #f)))))

(define (es-set-all-live owner items pred)
  (es-with-cursor owner (fn (cur) (es-set-all-live-loop items cur pred))))

(define (es-def-set-op proto name body-fn)
  (es-def-method-nc proto name
    (fn (this args) (body-fn this (es-req-coll this ES-SET-KEY "Set") (es-get-set-record (es-arg args 0)))) 1))

(define (es-map-find-idx items k i n)
  (js-tick)
  (cond ((>= i n) -1)
        ((es-same-value-zero (es-arg (es-arg items i) 0) k) i)
        (else (es-map-find-idx items k (+ i 1) n))))

(define (es-map-get-in items k)
  (let ((idx (es-map-find-idx items k 0 (es-arr-len items))))
    (if (< idx 0) ES-UNDEF (es-arg (es-arg items idx) 1))))

(define (es-map-set-in items k v)
  (let ((nk (if (= k 0) 0 k)))
    (let ((idx (es-map-find-idx items nk 0 (es-arr-len items))))
      (if (< idx 0) (es-arr-push items (es-args-2 nk v)) (rawset (es-arg items idx) "1" v)))))

(define (es-map-get-or-insert items k val-fn)
  (let ((idx (es-map-find-idx items k 0 (es-arr-len items))))
    (if (>= idx 0) (es-arg (es-arg items idx) 1)
        (let ((v (val-fn))) (es-map-set-in items k v) v))))

(define (es-coll-foreach-loop this items cb ta cur to-args)
  (js-tick)
  (let ((i (rawget cur "i")))
    (if (< i (es-arr-len items))
        (do (rawset cur "i" (+ i 1))
            (es-fn-call cb ta (to-args (es-arg items i) this))
            (es-coll-foreach-loop this items cb ta cur to-args))
        ES-UNDEF)))

(define (es-coll-foreach owner items cb ta to-args)
  (es-with-cursor owner (fn (cur) (es-coll-foreach-loop owner items cb ta cur to-args))))

(define (es-coll-init-iter this adder it nf is-map?)
  (js-tick)
  (let ((step (es-iter-step it nf)))
    (if (es-to-bool (es-obj-get step "done")) this
        (let ((val (es-obj-get step "value")))
          (if (and is-map? (not (es-object-or-fn? val)))
              (do (pcall (fn () (es-iter-close it)))
                  (es-throw-type-error "Iterator value is not an entry object")))
          (let-values ((ok res)
                       (pcall (fn ()
                                (es-fn-call adder this
                                  (if is-map? (es-args-2 (es-obj-get val 0) (es-obj-get val 1)) (es-args-1 val))))))
            (if (not ok) (do (pcall (fn () (es-iter-close it))) (fail res))
                (es-coll-init-iter this adder it nf is-map?)))))))

(define (es-map-groupby-loop items cb i n m-items)
  (js-tick)
  (if (< i n)
      (let ((el (es-arg items i)))
        (let ((k (es-fn-call cb ES-UNDEF (es-args-2 el i))))
          (let ((nk (if (= k 0) 0 k)))
            (let ((idx (es-map-find-idx m-items nk 0 (es-arr-len m-items))))
              (if (< idx 0)
                  (let ((bucket (es-arr-new))) (es-arr-push bucket el) (es-arr-push m-items (es-args-2 nk bucket)))
                  (es-arr-push (es-arg (es-arg m-items idx) 1) el)))))
        (es-map-groupby-loop items cb (+ i 1) n m-items))))

(define (es-def-coll-ctor global name proto slot-key adder-name is-map? weak?)
  (es-def-ctor global name proto
    (fn (this args)
      (es-require-new this name)
      (let ((init (es-arg args 0)))
        (rawset this slot-key (if weak? (js-weak-table) (es-arr-new)))
        (if (not (es-nullish? init))
            (let ((adder (es-require-fn (es-obj-get this adder-name) (.. name ".prototype." adder-name " is not a function")))
                  (it (es-open-iterable init)))
              (es-coll-init-iter this adder it (es-iter-get-next it) is-map?)))
        this)) 0))

(define (es-def-coll-method proto name len key cname body-fn)
  (es-def-method-nc proto name (fn (this args) (body-fn this (es-req-coll this key cname) args)) len))

; ---- Shared Set/WeakSet & Map/WeakMap prototype installers ----

(define (es-install-set-proto global obj-proto name key weak?)
  (let ((proto (es-obj-new-proto obj-proto)))
    (es-def-ro-tag proto name)
    (es-def-coll-method proto "add" 1 key name
      (fn (this items args)
        (let ((v (if weak? (es-require-weak-key (es-arg args 0)) (es-arg args 0))))
          (if weak? (rawset items v #t) (es-set-add-val items v))
          this)))
    (es-def-coll-method proto "has" 1 key name
      (fn (this items args)
        (let ((v (es-arg args 0)))
          (if weak?
              (and (es-weak-key? v) (not (= (rawget items v) nil)))
              (es-arr-includes items v 0 (es-arr-len items))))))
    (es-def-coll-method proto "delete" 1 key name
      (fn (this items args)
        (let ((v (es-arg args 0)))
          (if weak?
              (and (es-weak-key? v) (not (= (rawget items v) nil)) (do (rawset items v nil) #t))
              (es-delete-at items (es-arr-index-of items v 0 (es-arr-len items)) this)))))
    (es-def-coll-ctor global name proto key "add" #f weak?)
    proto))

(define (es-install-map-proto global obj-proto name key weak?)
  (let ((proto (es-obj-new-proto obj-proto)))
    (es-def-ro-tag proto name)
    (es-def-coll-method proto "get" 1 key name
      (fn (this items args)
        (let ((k (es-arg args 0)))
          (cond ((not weak?) (es-map-get-in items k))
                ((not (es-weak-key? k)) ES-UNDEF)
                (else (let ((v (rawget items k))) (if (= v nil) ES-UNDEF v)))))))
    (es-def-coll-method proto "set" 2 key name
      (fn (this items args)
        (let ((k (if weak? (es-require-weak-key (es-arg args 0)) (es-arg args 0)))
              (v (es-arg args 1)))
          (if weak? (rawset items k v) (es-map-set-in items k v))
          this)))
    (es-def-coll-method proto "has" 1 key name
      (fn (this items args)
        (let ((k (es-arg args 0)))
          (if weak?
              (and (es-weak-key? k) (not (= (rawget items k) nil)))
              (>= (es-map-find-idx items k 0 (es-arr-len items)) 0)))))
    (es-def-coll-method proto "delete" 1 key name
      (fn (this items args)
        (let ((k (es-arg args 0)))
          (if weak?
              (and (es-weak-key? k) (not (= (rawget items k) nil)) (do (rawset items k nil) #t))
              (es-delete-at items (es-map-find-idx items k 0 (es-arr-len items)) this)))))
    (es-def-coll-method proto "getOrInsert" 2 key name
      (fn (this items args)
        (let ((k (if weak? (es-require-weak-key (es-arg args 0)) (es-arg args 0))))
          (if weak?
              (let ((cur (rawget items k)))
                (if (= cur nil) (let ((v (es-arg args 1))) (rawset items k v) v) cur))
              (es-map-get-or-insert items k (fn () (es-arg args 1)))))))
    (es-def-coll-method proto "getOrInsertComputed" 2 key name
      (fn (this items args)
        (let ((k (if weak? (es-require-weak-key (es-arg args 0)) (es-arg args 0)))
              (cb (es-require-fn (es-arg args 1) "callback is not a function")))
          (if weak?
              (let ((cur (rawget items k)))
                (if (= cur nil)
                    (let ((v (es-fn-call cb ES-UNDEF (es-args-1 k))))
                      (rawset items k v)
                      v)
                    cur))
              (let ((nk (if (= k 0) 0 k)))
                (es-map-get-or-insert items nk (fn () (es-fn-call cb ES-UNDEF (es-args-1 nk)))))))))
    (es-def-coll-ctor global name proto key "set" #t weak?)
    proto))

; ---- Iterator consuming & lazy loops ----

(define (es-iter-drain-loop it nf out guard)
  (js-tick)
  (if (> guard 100000) (es-throw-range-error "iterator limit exceeded")
      (let ((step (es-iter-step it nf)))
        (if (es-to-bool (es-obj-get step "done")) out
            (do (es-arr-push out (es-obj-get step "value"))
                (es-iter-drain-loop it nf out (+ guard 1)))))))

(define (es-iter-foreach-loop it nf cb idx)
  (js-tick)
  (let ((step (es-iter-step it nf)))
    (if (es-to-bool (es-obj-get step "done")) ES-UNDEF
        (do (es-call-or-close it cb (es-args-2 (es-obj-get step "value") idx) ES-NIL)
            (es-iter-foreach-loop it nf cb (+ idx 1))))))

(define (es-iter-pred-loop it nf cb idx mode)
  (js-tick)
  (let ((step (es-iter-step it nf)))
    (if (es-to-bool (es-obj-get step "done"))
        (cond ((= mode "every") #t) ((= mode "some") #f) (else ES-UNDEF))
        (let ((v (es-obj-get step "value")))
          (let ((hit (es-to-bool (es-call-or-close it cb (es-args-2 v idx) ES-NIL))))
            (cond ((and (= mode "some") hit) (do (es-iter-close it) #t))
                  ((and (= mode "every") (not hit)) (do (es-iter-close it) #f))
                  ((and (= mode "find") hit) (do (es-iter-close it) v))
                  (else (es-iter-pred-loop it nf cb (+ idx 1) mode))))))))

(define (es-iter-reduce-loop it nf cb acc idx)
  (js-tick)
  (let ((step (es-iter-step it nf)))
    (if (es-to-bool (es-obj-get step "done")) acc
        (es-iter-reduce-loop it nf cb
          (es-call-or-close it cb (es-args-3 acc (es-obj-get step "value") idx) ES-NIL) (+ idx 1)))))

(define (es-iter-filter-next it nf pred state)
  (js-tick)
  (let ((step (es-iter-step it nf)))
    (if (es-to-bool (es-obj-get step "done"))
        (do (rawset state "done" #t) (es-iter-result ES-UNDEF #t))
        (let ((v (es-obj-get step "value")) (idx (rawget state "i")))
          (rawset state "i" (+ idx 1))
          (if (es-to-bool (es-call-or-close it pred (es-args-2 v idx) state))
              (es-iter-result v #f)
              (es-iter-filter-next it nf pred state))))))

(define (es-iter-drop-skip it nf state)
  (js-tick)
  (let ((rem (rawget state "rem")))
    (if (> rem 0)
        (let ((step (es-iter-step it nf)))
          (if (es-to-bool (es-obj-get step "done"))
              (do (rawset state "done" #t) #f)
              (do (rawset state "rem" (- rem 1)) (es-iter-drop-skip it nf state))))
        #t)))

(define (es-iter-chain-next state pull-next open-inner)
  (js-tick)
  (let ((inner (rawget state "inner")))
    (if (not (es-nil? inner))
        (let ((step (es-iter-step inner (rawget state "innerNext"))))
          (if (es-to-bool (es-obj-get step "done"))
              (do (rawset state "inner" ES-NIL) (rawset state "innerNext" ES-NIL)
                  (es-iter-chain-next state pull-next open-inner))
              (es-iter-result (es-obj-get step "value") #f)))
        (let ((next-spec (pull-next state)))
          (if (es-nil? next-spec)
              (do (rawset state "done" #t) (es-iter-result ES-UNDEF #t))
              (let ((ni (open-inner next-spec state)))
                (rawset state "inner" (rawget ni "it"))
                (rawset state "innerNext" (rawget ni "nf"))
                (es-iter-chain-next state pull-next open-inner)))))))

(define (es-close-inner st)
  (let ((inner (rawget st "inner")))
    (if (not (es-nil? inner)) (do (rawset st "inner" ES-NIL) (es-iter-close inner)))))

(define (es-parse-iter-limit this raw)
  (es-require-obj this "Iterator helper called on non-object")
  (let-values ((ok num-lim) (pcall (fn () (es-to-num raw))))
    (if (not ok) (do (pcall (fn () (es-iter-close this))) (fail num-lim))
        (do (if (es-nan? num-lim) (do (es-iter-close this) (es-throw-range-error "Invalid limit")))
            (let ((lim (es-to-int-or-inf num-lim)))
              (if (< lim 0) (do (es-iter-close this) (es-throw-range-error "Invalid limit")))
              lim)))))

(define (es-iter-step-or-done it nf st)
  (let ((step (es-iter-step it nf)))
    (if (es-to-bool (es-obj-get step "done"))
        (do (rawset st "done" #t) (es-iter-result ES-UNDEF #t))
        (es-iter-result (es-obj-get step "value") #f))))

(define (es-def-iter-cb proto name msg init-fn step-fn close-inner?)
  (es-def-method-nc proto name
    (fn (this args)
      (let ((cb (es-require-iter-cb this (es-arg args 0) msg))
            (nf (es-iter-get-next this))
            (state (es-pair "i" 0 "done" #f)))
        (if (not (es-nil? init-fn)) (init-fn state))
        (es-make-guarded-helper state
          (fn (st) (step-fn this nf cb st))
          (fn (st) (if close-inner? (es-close-inner st)) (es-iter-close this))))) 1))

(define (es-def-iter-lim proto name step-fn)
  (es-def-method-nc proto name
    (fn (this args)
      (let ((lim (es-parse-iter-limit this (es-arg args 0)))
            (nf (es-iter-get-next this))
            (state (table)))
        (rawset state "rem" lim)
        (es-make-guarded-helper state (fn (st) (step-fn this nf st)) (fn (st) (es-iter-close this))))) 1))

(define (es-def-iter-consumer proto name msg run-fn)
  (es-def-method-nc proto name
    (fn (this args)
      (let ((cb (es-require-iter-cb this (es-arg args 0) msg)))
        (run-fn this (es-iter-get-next this) cb args))) 1))

; ---- Iterator.concat / Iterator.zip / Iterator.zipKeyed ----

(define (es-iter-concat-collect args i n out)
  (js-tick)
  (if (>= i n) out
      (let ((item (es-require-obj (es-arg args i) "Iterator.concat argument is not an object")))
        (let ((method (es-require-fn (es-obj-get item (es-well-known-sym "iterator")) "Iterator.concat argument is not iterable")))
          (es-arr-push out (es-pair "obj" item "method" method))
          (es-iter-concat-collect args (+ i 1) n out)))))

(define (es-zip-parse-mode options)
  (cond ((es-undef? options) "shortest")
        ((not (es-object-or-fn? options)) (es-throw-type-error "options must be an object"))
        (else
         (let ((m (es-obj-get options "mode")))
           (cond ((es-undef? m) "shortest")
                 ((not (es-str? m)) (es-throw-type-error "Invalid zip mode"))
                 ((or (= m "shortest") (= m "longest") (= m "strict")) m)
                 (else (es-throw-type-error "Invalid zip mode")))))))

(define (es-zip-close-all-acc recs open i has-err err silent)
  (js-tick)
  (if (< i 0)
      (if (and has-err (not silent)) (fail err) ES-UNDEF)
      (if (es-arg open i)
          (do (rawset open (es-num-to-str i) #f)
              (let-values ((ok res) (pcall (fn () (es-iter-close (rawget (es-arg recs i) "it")))))
                (if (and (not ok) (not has-err))
                    (es-zip-close-all-acc recs open (- i 1) #t res silent)
                    (es-zip-close-all-acc recs open (- i 1) has-err err silent))))
          (es-zip-close-all-acc recs open (- i 1) has-err err silent))))

(define (es-zip-close-all recs open i silent) (es-zip-close-all-acc recs open i #f ES-NIL silent))

(define (es-zip-try recs open n input-it thunk)
  (let-values ((ok res) (pcall thunk))
    (if ok res
        (do (es-zip-close-all recs open (- n 1) #t)
            (if (not (es-nil? input-it)) (pcall (fn () (es-iter-close input-it))))
            (fail res)))))

(define (es-zip-open-push recs open len input-it val)
  (let ((it (es-zip-try recs open len input-it (fn () (es-get-iterator-flattenable val)))))
    (let ((nf (es-zip-try recs open len input-it (fn () (es-iter-get-next it)))))
      (es-arr-push recs (es-pair "it" it "nf" nf))
      (es-arr-push open #t))))

(define (es-zip-stream-iters input-it input-nf out open)
  (js-tick)
  (let ((len (es-arr-len out)))
    (let ((step (es-zip-try out open len ES-NIL (fn () (es-iter-step input-it input-nf)))))
      (if (es-zip-try out open len ES-NIL (fn () (es-to-bool (es-obj-get step "done")))) out
          (let ((val (es-zip-try out open len ES-NIL (fn () (es-obj-get step "value")))))
            (es-zip-open-push out open len input-it val)
            (es-zip-stream-iters input-it input-nf out open))))))

(define (es-zip-step-one recs open n i)
  (let ((rec (es-arg recs i)))
    (rawset open (es-num-to-str i) #f)
    (let ((step (es-zip-try recs open n ES-NIL (fn () (es-iter-step (rawget rec "it") (rawget rec "nf"))))))
      (es-pair "done" (es-zip-try recs open n ES-NIL (fn () (es-to-bool (es-obj-get step "done")))) "step" step))))

(define (es-zip-step-all recs open padding results i n any-open any-done mode)
  (js-tick)
  (if (>= i n) (es-pair "anyOpen" any-open "anyDone" any-done)
      (if (not (es-arg open i))
          (do (es-arr-push results (if (es-nil? padding) ES-UNDEF (es-arg padding i)))
              (es-zip-step-all recs open padding results (+ i 1) n any-open #t mode))
          (let ((sr (es-zip-step-one recs open n i)))
            (if (rawget sr "done")
                (if (= mode "shortest") (es-pair "anyOpen" any-open "anyDone" #t)
                    (do (es-arr-push results (if (es-nil? padding) ES-UNDEF (es-arg padding i)))
                        (es-zip-step-all recs open padding results (+ i 1) n any-open #t mode)))
                (let ((val (es-zip-try recs open n ES-NIL (fn () (es-obj-get (rawget sr "step") "value")))))
                  (rawset open (es-num-to-str i) #t)
                  (es-arr-push results val)
                  (es-zip-step-all recs open padding results (+ i 1) n #t any-done mode)))))))

(define (es-zip-step-strict recs open results i n first-done)
  (js-tick)
  (if (>= i n) (if first-done "all-done" "ok")
      (let ((sr (es-zip-step-one recs open n i)))
        (if (rawget sr "done")
            (if (or (= i 0) first-done) (es-zip-step-strict recs open results (+ i 1) n #t) "mismatch")
            (if first-done (do (rawset open (es-num-to-str i) #t) "mismatch")
                (let ((val (es-zip-try recs open n ES-NIL (fn () (es-obj-get (rawget sr "step") "value")))))
                  (rawset open (es-num-to-str i) #t)
                  (es-arr-push results val)
                  (es-zip-step-strict recs open results (+ i 1) n #f)))))))

(define (es-zip-make-iter recs open mode padding finish-fn)
  (let ((n (es-arr-len recs)) (state (table)))
    (es-make-guarded-helper state
      (fn (st)
        (if (= n 0) (do (rawset st "done" #t) (es-iter-result ES-UNDEF #t))
            (let ((vals (es-arr-new)))
              (if (= mode "strict")
                  (let ((status (es-zip-step-strict recs open vals 0 n #f)))
                    (cond ((= status "ok") (es-iter-result (es-fn-call finish-fn ES-UNDEF (es-args-1 vals)) #f))
                          ((= status "all-done") (do (rawset st "done" #t) (es-iter-result ES-UNDEF #t)))
                          (else (do (rawset st "done" #t) (es-zip-close-all recs open (- n 1) #t)
                                    (es-throw-type-error "Iterator.zip strict mode length mismatch")))))
                  (let ((sr (es-zip-step-all recs open padding vals 0 n #f #f mode)))
                    (if (if (= mode "shortest") (rawget sr "anyDone") (not (rawget sr "anyOpen")))
                        (do (rawset st "done" #t)
                            (if (= mode "shortest") (es-zip-close-all recs open (- n 1) #f))
                            (es-iter-result ES-UNDEF #t))
                        (es-iter-result (es-fn-call finish-fn ES-UNDEF (es-args-1 vals)) #f)))))))
      (fn (st) (es-zip-close-all recs open (- n 1) #f)))))

(define (es-zip-fill-undef out i n)
  (js-tick)
  (if (>= i n) out (do (es-arr-push out ES-UNDEF) (es-zip-fill-undef out (+ i 1) n))))

(define (es-zip-pad-iter-loop it nf i n out)
  (js-tick)
  (if (>= i n) (do (es-iter-close it) out)
      (let ((step (es-iter-step it nf)))
        (if (es-to-bool (es-obj-get step "done")) (es-zip-fill-undef out i n)
            (do (es-arr-push out (es-obj-get step "value")) (es-zip-pad-iter-loop it nf (+ i 1) n out))))))

(define (es-zip-build-padding-arr pad-opt n)
  (if (es-undef? pad-opt) (es-zip-fill-undef (es-arr-new) 0 n)
      (do (es-require-obj pad-opt "padding must be an object")
          (let ((it (es-open-iterable pad-opt)))
            (es-zip-pad-iter-loop it (es-iter-get-next it) 0 n (es-arr-new))))))

(define (es-zipkeyed-collect obj ks i n recs open src-keys)
  (js-tick)
  (if (>= i n) src-keys
      (let ((k (es-arg ks i)) (len (es-arr-len recs)))
        (let ((pd (es-zip-try recs open len ES-NIL (fn () (es-get-own-desc obj k)))))
          (if (and (es-object-or-fn? pd) (es-to-bool (es-obj-get pd "enumerable")))
              (let ((v (es-zip-try recs open len ES-NIL (fn () (es-obj-get obj k)))))
                (if (not (es-undef? v))
                    (do (es-zip-open-push recs open len ES-NIL v) (es-arr-push src-keys k)))))
          (es-zipkeyed-collect obj ks (+ i 1) n recs open src-keys)))))

(define (es-zipkeyed-build-padding pad-opt src-keys i n out)
  (js-tick)
  (if (>= i n) out
      (do (es-arr-push out (if (es-undef? pad-opt) ES-UNDEF (es-obj-get pad-opt (es-arg src-keys i))))
          (es-zipkeyed-build-padding pad-opt src-keys (+ i 1) n out))))

(define (es-zipkeyed-assign obj keys vals i n)
  (js-tick)
  (if (>= i n) obj
      (do (rawset obj (es-arg keys i) (es-arg vals i)) (es-zipkeyed-assign obj keys vals (+ i 1) n))))

(define (es-zip-with-opts args build-fn)
  (let ((iterables (es-require-obj (es-arg args 0) "Iterator.zip iterables must be an object"))
        (options (es-arg args 1)))
    (let ((mode (es-zip-parse-mode options)))
      (let ((pad-opt (if (and (= mode "longest") (not (es-undef? options))) (es-obj-get options "padding") ES-UNDEF)))
        (if (and (= mode "longest") (not (es-undef? pad-opt))) (es-require-obj pad-opt "padding must be an object"))
        (build-fn iterables mode pad-opt)))))

; ---- DisposableStack, AsyncDisposableStack & FinalizationRegistry helpers ----

(define (es-make-supp-err global err suppressed)
  (let ((sc (rawget global "SuppressedError")))
    (if (es-fn? sc) (es-new sc (es-args-3 err suppressed "An error was suppressed during disposal.")) err)))

(define (es-disp-acc global has-err err next) (if has-err (es-make-supp-err global next err) next))

(define (es-disp-run-sync stack i has-err err global)
  (js-tick)
  (if (< i 0) (if has-err (fail (es-err-wrap err)) ES-UNDEF)
      (let-values ((ok res) (pcall (es-arg stack i)))
        (if ok (es-disp-run-sync stack (- i 1) has-err err global)
            (es-disp-run-sync stack (- i 1) #t (es-disp-acc global has-err err (es-normalize-err res)) global)))))

(define (es-disp-run-async stack i has-err err global prom-ctor resolve reject)
  (js-tick)
  (if (< i 0) (es-fn-call (if has-err reject resolve) ES-UNDEF (es-args-1 (if has-err err ES-UNDEF)))
      (let-values ((ok res) (pcall (es-arg stack i)))
        (if (not ok)
            (es-disp-run-async stack (- i 1) #t (es-disp-acc global has-err err (es-normalize-err res)) global prom-ctor resolve reject)
            (let ((p (es-fn-call (es-obj-get prom-ctor "resolve") prom-ctor (es-args-1 res))))
              (es-fn-call (es-obj-get p "then") p
                (es-args-2
                  (es-fn-wrap-native (fn (t a) (es-disp-run-async stack (- i 1) has-err err global prom-ctor resolve reject) ES-UNDEF) "" 1)
                  (es-fn-wrap-native (fn (t a) (es-disp-run-async stack (- i 1) #t (es-disp-acc global has-err err (es-arg a 0)) global prom-ctor resolve reject) ES-UNDEF) "" 1))))))))

(define (es-disp-get-method val async?)
  (let ((am (if async? (es-obj-get val (es-well-known-sym "asyncDispose")) ES-UNDEF)))
    (if (not (es-nullish? am)) (es-require-fn am "Symbol.asyncDispose is not a function")
        (let ((sm (es-obj-get val (es-well-known-sym "dispose"))))
          (if (es-nullish? sm)
              (es-throw-type-error (if async? "Object is not async disposable" "Object is not disposable"))
              (es-require-fn sm "Symbol.dispose is not a function"))))))

(define (es-require-live-disp this key name)
  (let ((st (es-req-coll this key name)))
    (if (rawget st "disposed") (es-throw-ref-error (.. name " has already been disposed")))
    st))

(define (es-disp-push this key name val has-val? cb-arg)
  (let ((st (es-require-live-disp this key name))
        (cb (es-require-fn cb-arg "onDispose must be callable")))
    (es-arr-push (rawget st "stack") (fn () (es-fn-call cb ES-UNDEF (if has-val? (es-args-1 val) (es-args-0)))))
    (if has-val? val ES-UNDEF)))

(define (es-install-disp-stack global obj-proto name key async?)
  (let ((proto (es-obj-new-proto obj-proto))
        (disp-name (if async? "disposeAsync" "dispose"))
        (disp-sym (es-well-known-sym (if async? "asyncDispose" "dispose"))))
    (es-def-ro-tag proto name)
    (es-def-getter-ne proto "disposed" (fn (this args) (rawget (es-req-coll this key name) "disposed")))
    (es-def-method-nc proto "use"
      (fn (this args)
        (let ((st (es-require-live-disp this key name)) (val (es-arg args 0)))
          (if (es-nullish? val)
              (do (if async? (es-arr-push (rawget st "stack") (fn () ES-UNDEF))) val)
              (do (es-require-obj val "Disposable resource must be an object")
                  (let ((m (es-disp-get-method val async?)))
                    (es-arr-push (rawget st "stack") (fn () (es-fn-call m val (es-args-0)))))
                  val)))) 1)
    (es-def-method-nc proto "adopt" (fn (this args) (es-disp-push this key name (es-arg args 0) #t (es-arg args 1))) 2)
    (es-def-method-nc proto "defer" (fn (this args) (es-disp-push this key name ES-UNDEF #f (es-arg args 0))) 1)
    (es-def-method-nc proto "move"
      (fn (this args)
        (let ((st (es-require-live-disp this key name))
              (ns (es-pair "stack" (rawget st "stack") "disposed" #f))
              (o (es-obj-new-proto proto)))
          (rawset o key ns)
          (rawset st "stack" (es-arr-new))
          (rawset st "disposed" #t)
          o)) 0)
    (let ((disp-fn
            (es-def-method-nc proto disp-name
              (fn (this args)
                (if async?
                    (let ((prom-ctor (rawget global "Promise")))
                      (let-values ((sok st) (pcall (fn () (es-req-coll this key name))))
                        (if (not sok)
                            (es-fn-call (es-obj-get prom-ctor "reject") prom-ctor (es-args-1 (es-normalize-err st)))
                            (if (rawget st "disposed")
                                (es-fn-call (es-obj-get prom-ctor "resolve") prom-ctor (es-args-1 ES-UNDEF))
                                (let ((entries (rawget st "stack")))
                                  (rawset st "stack" (es-arr-new))
                                  (rawset st "disposed" #t)
                                  (es-new prom-ctor (es-args-1 (es-fn-wrap-native
                                    (fn (t a)
                                      (es-disp-run-async entries (- (es-arr-len entries) 1) #f ES-NIL global prom-ctor (es-arg a 0) (es-arg a 1))
                                      ES-UNDEF) "" 2))))))))
                    (let ((st (es-req-coll this key name)))
                      (if (rawget st "disposed") ES-UNDEF
                          (let ((entries (rawget st "stack")))
                            (rawset st "stack" (es-arr-new))
                            (rawset st "disposed" #t)
                            (es-disp-run-sync entries (- (es-arr-len entries) 1) #f ES-NIL global)))))) 0)))
      (es-def-non-enum proto disp-sym disp-fn))
    (es-def-ctor global name proto
      (fn (this args)
        (es-require-new this name)
        (rawset this key (es-pair "stack" (es-arr-new) "disposed" #f))
        this) 0)))

(define (es-finreg-unreg st cells token i n keep removed)
  (js-tick)
  (if (>= i n) (do (rawset st "cells" keep) removed)
      (let ((cell (es-arg cells i)))
        (if (es-same-value (rawget cell "token") token)
            (es-finreg-unreg st cells token (+ i 1) n keep #t)
            (do (es-arr-push keep cell) (es-finreg-unreg st cells token (+ i 1) n keep removed))))))

; ---- Installer ----

(define (es-install-collections global obj-proto)
  (let ((sym-iter (es-well-known-sym "iterator"))
        (sym-tag (es-well-known-sym "toStringTag")))

    ; ---- Iterator ----
    (let ((iter-proto (es-obj-new-proto obj-proto)))
      (rawset ES-R "Iterator.prototype" iter-proto)
      (let ((wrap-iter-proto (es-obj-new-proto iter-proto))
            (helper-iter-proto (es-obj-new-proto iter-proto)))
        (rawset ES-R "WrapForValidIterator.prototype" wrap-iter-proto)
        (rawset ES-R "IteratorHelper.prototype" helper-iter-proto)
        (es-def-ro-tag helper-iter-proto "Iterator Helper")
        (es-def-method-nc wrap-iter-proto "next"
          (fn (this args)
            (let ((it (es-slot this ES-WRAP-ITER-KEY "WrapForValidIterator.prototype.next called on incompatible receiver")))
              (es-iter-step it (rawget this ES-WRAP-NEXT-KEY)))) 0)
        (es-def-method-nc wrap-iter-proto "return"
          (fn (this args)
            (let ((it (es-slot this ES-WRAP-ITER-KEY "WrapForValidIterator.prototype.return called on incompatible receiver")))
              (let ((ret (es-obj-get it "return")))
                (if (es-nullish? ret) (es-iter-result ES-UNDEF #t)
                    (do (es-require-fn ret "return is not a function")
                        (es-require-obj (es-fn-call ret it (es-args-0)) "iterator return result is not an object")))))) 0))
      (es-def-sym-method iter-proto sym-iter "[Symbol.iterator]" (fn (this args) this) 0)
      (es-def-sym-method iter-proto (es-well-known-sym "dispose") "[Symbol.dispose]"
        (fn (this args)
          (let ((ret (es-obj-get this "return")))
            (if (not (es-nullish? ret)) (do (es-require-fn ret "return is not a function") (es-fn-call ret this (es-args-0)))))
          ES-UNDEF) 0)
      (es-def-iter-ignored-accessor iter-proto iter-proto sym-tag "Iterator" "[Symbol.toStringTag]")
      (es-def-method-nc iter-proto "toArray"
        (fn (this args)
          (es-require-obj this "Iterator.prototype.toArray called on non-object")
          (es-iter-drain-loop this (es-iter-get-next this) (es-arr-new) 0)) 0)
      (es-def-iter-cb iter-proto "map" "mapper is not a function" ES-NIL
        (fn (this nf mapper st)
          (let ((step (es-iter-step this nf)))
            (if (es-to-bool (es-obj-get step "done"))
                (do (rawset st "done" #t) (es-iter-result ES-UNDEF #t))
                (let ((idx (rawget st "i")))
                  (rawset st "i" (+ idx 1))
                  (es-iter-result (es-call-or-close this mapper (es-args-2 (es-obj-get step "value") idx) st) #f))))) #f)
      (es-def-iter-cb iter-proto "filter" "predicate is not a function" ES-NIL
        (fn (this nf pred st) (es-iter-filter-next this nf pred st)) #f)
      (es-def-iter-cb iter-proto "flatMap" "mapper is not a function"
        (fn (s) (rawset s "inner" ES-NIL) (rawset s "innerNext" ES-NIL))
        (fn (this nf mapper st)
          (es-iter-chain-next st
            (fn (s)
              (let ((step (es-iter-step this nf)))
                (if (es-to-bool (es-obj-get step "done")) ES-NIL
                    (let ((idx (rawget s "i")))
                      (rawset s "i" (+ idx 1))
                      (es-call-or-close this mapper (es-args-2 (es-obj-get step "value") idx) s)))))
            (fn (mapped s)
              (let-values ((ok ni) (pcall (fn () (es-get-iterator-flattenable mapped))))
                (if (not ok) (do (rawset s "done" #t) (pcall (fn () (es-iter-close this))) (fail ni))
                    (let-values ((nok nnf) (pcall (fn () (es-iter-get-next ni))))
                      (if (not nok) (do (rawset s "done" #t) (pcall (fn () (es-iter-close this))) (fail nnf))
                          (es-pair "it" ni "nf" nnf)))))))) #t)
      (es-def-iter-lim iter-proto "take"
        (fn (this nf st)
          (let ((rem (rawget st "rem")))
            (if (<= rem 0) (do (rawset st "done" #t) (es-iter-close this) (es-iter-result ES-UNDEF #t))
                (do (rawset st "rem" (- rem 1)) (es-iter-step-or-done this nf st))))))
      (es-def-iter-lim iter-proto "drop"
        (fn (this nf st)
          (if (not (es-iter-drop-skip this nf st)) (es-iter-result ES-UNDEF #t) (es-iter-step-or-done this nf st))))
      (es-def-iter-consumer iter-proto "reduce" "reducer is not a function"
        (fn (this nf cb args)
          (if (>= (es-arg-len args) 2) (es-iter-reduce-loop this nf cb (es-arg args 1) 0)
              (let ((first (es-iter-step this nf)))
                (if (es-to-bool (es-obj-get first "done"))
                    (es-throw-type-error "Reduce of empty iterator with no initial value")
                    (es-iter-reduce-loop this nf cb (es-obj-get first "value") 1))))))
      (es-def-iter-consumer iter-proto "forEach" "callback is not a function"
        (fn (this nf cb args) (es-iter-foreach-loop this nf cb 0)))
      (es-def-iter-consumer iter-proto "some" "predicate is not a function"
        (fn (this nf cb args) (es-iter-pred-loop this nf cb 0 "some")))
      (es-def-iter-consumer iter-proto "every" "predicate is not a function"
        (fn (this nf cb args) (es-iter-pred-loop this nf cb 0 "every")))
      (es-def-iter-consumer iter-proto "find" "predicate is not a function"
        (fn (this nf cb args) (es-iter-pred-loop this nf cb 0 "find")))
      (let ((IterCtor
              (es-def-ctor global "Iterator" iter-proto
                (fn (this args)
                  (let ((nt (if (es-object-or-fn? this) (rawget this ES-NEW-TGT-KEY) ES-NIL)))
                    (if (or (es-nil? nt) (rawequal nt (rawget global "Iterator")))
                        (es-throw-type-error "Abstract class Iterator not directly constructable")
                        this))) 0)))
        (es-def-iter-ignored-accessor iter-proto iter-proto "constructor" IterCtor "constructor")
        (es-def-method-nc IterCtor "from" (fn (this args) (es-get-iterator-from-val (es-arg args 0))) 1)
        (es-def-method-nc IterCtor "concat"
          (fn (this args)
            (let ((specs (es-iter-concat-collect args 0 (es-arg-len args) (es-arr-new)))
                  (state (es-pair "i" 0 "inner" ES-NIL)))
              (rawset state "innerNext" ES-NIL)
              (es-make-guarded-helper state
                (fn (st)
                  (es-iter-chain-next st
                    (fn (s)
                      (let ((idx (rawget s "i")))
                        (if (>= idx (es-arr-len specs)) ES-NIL (do (rawset s "i" (+ idx 1)) (es-arg specs idx)))))
                    (fn (rec s)
                      (let ((it (es-require-obj (es-fn-call (rawget rec "method") (rawget rec "obj") (es-args-0)) "iterator is not an object")))
                        (es-pair "it" it "nf" (es-iter-get-next it))))))
                es-close-inner))) 0)
        (es-def-method-nc IterCtor "zip"
          (fn (this args)
            (es-zip-with-opts args
              (fn (iterables mode pad-opt)
                (let ((input-it (es-open-iterable iterables)) (recs (es-arr-new)) (open (es-arr-new)))
                  (es-zip-stream-iters input-it (es-iter-get-next input-it) recs open)
                  (let ((padding (es-zip-try recs open (es-arr-len recs) ES-NIL
                                   (fn () (if (= mode "longest") (es-zip-build-padding-arr pad-opt (es-arr-len recs)) ES-NIL)))))
                    (es-zip-make-iter recs open mode padding
                      (es-fn-wrap-native (fn (ft fa)
                        (let ((arr (es-arg fa 0))) (es-def-data-desc arr "length" (es-arr-len arr) #t #f #f) arr)) "finish" 1))))))) 1)
        (es-def-method-nc IterCtor "zipKeyed"
          (fn (this args)
            (es-zip-with-opts args
              (fn (iterables mode pad-opt)
                (let ((ks (es-own-keys iterables #t #t)) (recs (es-arr-new)) (open (es-arr-new)) (src-keys (es-arr-new)))
                  (es-zipkeyed-collect iterables ks 0 (es-arr-len ks) recs open src-keys)
                  (let ((n (es-arr-len src-keys)))
                    (let ((padding (es-zip-try recs open (es-arr-len recs) ES-NIL
                                     (fn () (if (= mode "longest") (es-zipkeyed-build-padding pad-opt src-keys 0 n (es-arr-new)) ES-NIL)))))
                      (es-zip-make-iter recs open mode padding
                        (es-fn-wrap-native (fn (ft fa)
                          (es-zipkeyed-assign (es-obj-new-proto ES-NULL) src-keys (es-arg fa 0) 0 n)) "finish" 1)))))))) 1)))

    ; ---- Set & WeakSet ----
    (let ((set-proto (es-install-set-proto global obj-proto "Set" ES-SET-KEY #f))
          (set-iter-proto (es-install-coll-iter-proto (rawget ES-R "Iterator.prototype") ES-SET-ITER-KEY "Set Iterator")))
      (let ((sv (es-def-coll-iter set-proto "values" set-iter-proto ES-SET-ITER-KEY ES-SET-KEY "Set" (fn (v) v))))
        (es-def-non-enum set-proto "keys" sv)
        (es-def-non-enum set-proto sym-iter sv))
      (es-def-coll-iter set-proto "entries" set-iter-proto ES-SET-ITER-KEY ES-SET-KEY "Set" (fn (v) (es-args-2 v v)))
      (es-def-coll-method set-proto "clear" 0 ES-SET-KEY "Set" (fn (this items args) (rawset items "length" 0) ES-UNDEF))
      (es-def-coll-method set-proto "forEach" 1 ES-SET-KEY "Set"
        (fn (this items args)
          (let ((cb (es-require-fn (es-arg args 0) "callback is not a function")))
            (es-coll-foreach this items cb (es-arg args 1) (fn (v s) (es-args-3 v v s))))))
      (es-def-set-op set-proto "union"
        (fn (this ai rec)
          (let ((out (es-set-copy-new ai)))
            (es-set-drain-keys (es-set-open-keys rec) (fn (v) (es-set-add-val out v)))
            (es-set-make set-proto out))))
      (es-def-set-op set-proto "intersection"
        (fn (this ai rec)
          (let ((out (es-arr-new)))
            (if (<= (es-arr-len ai) (rawget rec "size"))
                (es-set-each-this ai 0 (es-arr-len ai) (fn (v) (if (es-set-rec-has rec v) (es-set-add-val out v))))
                (es-set-drain-keys (es-set-open-keys rec) (fn (v) (if (es-arr-includes ai v 0 (es-arr-len ai)) (es-set-add-val out v)))))
            (es-set-make set-proto out))))
      (es-def-set-op set-proto "difference"
        (fn (this ai rec)
          (if (<= (es-arr-len ai) (rawget rec "size"))
              (let ((out (es-arr-new)))
                (es-set-each-this ai 0 (es-arr-len ai) (fn (v) (if (not (es-set-rec-has rec v)) (es-set-add-val out v))))
                (es-set-make set-proto out))
              (let ((out (es-set-copy-new ai)))
                (es-set-drain-keys (es-set-open-keys rec) (fn (v) (es-set-remove-val out v)))
                (es-set-make set-proto out)))))
      (es-def-set-op set-proto "symmetricDifference"
        (fn (this ai rec)
          (let ((out (es-set-copy-new ai)))
            (es-set-drain-keys (es-set-open-keys rec)
              (fn (v)
                (if (es-arr-includes ai v 0 (es-arr-len ai))
                    (es-set-remove-val out v)
                    (if (not (es-arr-includes out v 0 (es-arr-len out))) (es-set-add-val out v)))))
            (es-set-make set-proto out))))
      (es-def-set-op set-proto "isSubsetOf"
        (fn (this ai rec)
          (and (<= (es-arr-len ai) (rawget rec "size"))
               (es-set-all-live this ai (fn (v) (es-set-rec-has rec v))))))
      (es-def-set-op set-proto "isSupersetOf"
        (fn (this ai rec)
          (and (>= (es-arr-len ai) (rawget rec "size"))
               (es-set-all-keys (es-set-open-keys rec) (fn (v) (es-arr-includes ai v 0 (es-arr-len ai)))))))
      (es-def-set-op set-proto "isDisjointFrom"
        (fn (this ai rec)
          (if (<= (es-arr-len ai) (rawget rec "size"))
              (es-set-all-live this ai (fn (v) (not (es-set-rec-has rec v))))
              (es-set-all-keys (es-set-open-keys rec) (fn (v) (not (es-arr-includes ai v 0 (es-arr-len ai))))))))
      (es-def-getter-ne set-proto "size" (fn (this args) (es-arr-len (es-req-coll this ES-SET-KEY "Set"))))
      (es-def-species (rawget global "Set")))
    (es-install-set-proto global obj-proto "WeakSet" ES-WS-KEY #t)

    ; ---- Map & WeakMap ----
    (let ((map-proto (es-install-map-proto global obj-proto "Map" ES-MAP-KEY #f))
          (map-iter-proto (es-install-coll-iter-proto (rawget ES-R "Iterator.prototype") ES-MAP-ITER-KEY "Map Iterator")))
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
      (let ((MapCtor (rawget global "Map")))
        (es-def-species MapCtor)
        (es-def-method-nc MapCtor "groupBy"
          (fn (this args)
            (let ((items (es-to-iterable-arr (es-arg args 0)))
                  (cb (es-require-fn (es-arg args 1) "callback is not a function"))
                  (m (es-obj-new-proto map-proto)) (m-items (es-arr-new)))
              (rawset m ES-MAP-KEY m-items)
              (es-map-groupby-loop items cb 0 (es-arr-len items) m-items)
              m)) 2)))
    (es-install-map-proto global obj-proto "WeakMap" ES-WM-KEY #t)

    ; ---- DisposableStack, AsyncDisposableStack, WeakRef & FinalizationRegistry ----
    (es-install-disp-stack global obj-proto "DisposableStack" ES-DISP-SYNC-KEY #f)
    (es-install-disp-stack global obj-proto "AsyncDisposableStack" ES-DISP-ASYNC-KEY #t)
    (let ((wr-proto (es-obj-new-proto obj-proto)))
      (es-def-ro-tag wr-proto "WeakRef")
      (es-def-method-nc wr-proto "deref" (fn (this args) (es-slot this ES-WEAKREF-KEY "Method WeakRef.prototype.deref called on incompatible receiver")) 0)
      (es-def-ctor global "WeakRef" wr-proto
        (fn (this args)
          (es-require-new this "WeakRef")
          (rawset this ES-WEAKREF-KEY (es-require-weak-key (es-arg args 0)))
          this) 1))
    (let ((fr-proto (es-obj-new-proto obj-proto)))
      (es-def-ro-tag fr-proto "FinalizationRegistry")
      (es-def-method-nc fr-proto "register"
        (fn (this args)
          (let ((st (es-slot this ES-FINREG-KEY "Method FinalizationRegistry.prototype.register called on incompatible receiver"))
                (target (es-require-weak-key (es-arg args 0)))
                (held (es-arg args 1))
                (token (es-arg args 2)))
            (if (es-same-value target held) (es-throw-type-error "Target and held value cannot be the same"))
            (if (not (es-undef? token)) (es-require-weak-key token))
            (let ((cell (es-pair "target" target "held" held)))
              (rawset cell "token" token)
              (es-arr-push (rawget st "cells") cell))
            ES-UNDEF)) 2)
      (es-def-method-nc fr-proto "unregister"
        (fn (this args)
          (let ((st (es-slot this ES-FINREG-KEY "Method FinalizationRegistry.prototype.unregister called on incompatible receiver"))
                (token (es-require-weak-key (es-arg args 0))))
            (es-finreg-unreg st (rawget st "cells") token 0 (es-arr-len (rawget st "cells")) (es-arr-new) #f))) 1)
      (es-def-ctor global "FinalizationRegistry" fr-proto
        (fn (this args)
          (es-require-new this "FinalizationRegistry")
          (let ((cb (es-require-fn (es-arg args 0) "FinalizationRegistry cleanup callback must be callable")))
            (rawset this ES-FINREG-KEY (es-pair "cb" cb "cells" (es-arr-new))))
          this) 1)))
  global)

(rawset ES-R "install-collections" es-install-collections)
