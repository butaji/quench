(define (js-args start policy parse engine argv)
  (if (packed?)
    (js-packed (ready-run start) policy parse engine argv)
    (in-file argv "FILE.js|FILE.ts [module]"
      (fn (file src more)
        (let* ((made
                 (goal-tree parse src file
                   (if (if (module-file? file) #t (if (%null? more) #f (%eq? (%car more) (quote module))))
                     (quote module)
                     (quote script))))
               (goal (%car made))
               (tree (%cdr made)))
          (if (failed-tree? tree)
            (%cons (quote error)
              (%symcat "Uncaught SyntaxError: " (%symcat file (%symcat ": " (%sys-text (%cdr tree))))))
            (js-started (ready-run start) policy parse engine tree file goal)))))))
(define (js-started ready policy parse engine tree file goal)
  (js-run-p (engine-in ready (fn () (engine (heat-by policy "+")))) (if (%null? policy) policy (hot-heat policy)) parse
    tree file goal))
(define (on-trial? tree) (-> (ParseOut) truth) (match tree ((ParseOk _ said _) (%lt 0 (%and said 2))) (else #f)))
(define (packed-strip-shell! ready) (-> (RunRec) int)
  (let ((g (realm-g (run-prim ready))))
    (begin
      (each (fn (k) (obj-delete g k)) (quote (print load loadString read readFile readbuffer printErr runString)))
      0)))
(define (packed-tree ready tree) (-> (RunRec ParseOut) ParseOut)
  (match tree
    ((ParseOk body said _)
     (begin
       (if (pair? body) (packed-strip-shell! ready) 0)
       (world-spec! (run-world ready)
         (if (%lt 0 (%and said 2)) (Trial (%sys-clock) 0 (quote ()) host-name?) (quote ())))
       tree))
    (else tree)))
(define READ-ONCE 409600)
(define (js-packed ready policy parse engine argv)
  (let* ((file (if (pair? argv) (%car argv) "-")) (src (if (%eq (%symbyte file 0) 45) (quote ()) (%sys-read file))))
    (if (if (%null? src) #t (if (%lt READ-ONCE (%byte-len src)) #t (node-told?)))
      ASKS-NODE
      (let* ((as (if (module-file? file) (quote module) (quote script)))
             (first (parse src file (Again (Unaided as))))
             (module?
               (if (failed-tree? first)
                 (if (ts-file? file) (if (%eq? as (quote script)) (not (%eq? (%cdr first) ASKS-NODE)) #f) #f)
                 #f))
             (goal (if module? (quote module) as))
             (tree (if module? (parse src file (Again (Unaided (quote module)))) first)))
        (cond
          ((if (%null? policy) (on-trial? tree) #f) ASKS-NODE)
          ((not (failed-tree? tree)) (js-started ready policy parse engine (packed-tree ready tree) file goal))
          ((if (%lt (%find src "http" 0) 0) #t (not (all-serve? parse (list file) (quote ())))) ASKS-NODE)
          (else
            (js-started ready policy parse engine (packed-tree ready (%cdr (goal-tree parse src file (quote module))))
              file (quote module))))))))
(define (all-serve? parse left seen) (-> ((-> (sym sym Goal) ParseOut) (seq sym) (NameMap bool)) truth)
  (if (%null? left)
    #t
    (let* ((path (%car left)) (src (%sys-read path)))
      (cond
        ((nm-has? seen path) (all-serve? parse (%cdr left) seen))
        ((if (%null? src) #t (not (%eq? (module-kind file-now path) (quote module)))) #f)
        (else
          (match (parse src path (Again (Serving (quote module))))
            ((ParseOk items _ _) (all-serve? parse (app (near-files path items) (%cdr left)) (nm-add seen path)))
            (else #f)))))))
(define (near-files path items) (-> (sym (seq Tree)) (seq sym))
  (concat-map
    (fn (s)
      (let ((from (if (case (node-tag s) ((Import ExportAll ExportFrom) #t) (else #f)) (text-or-empty (kid s 1)) "")))
        (if (starts? "." from) (list (path-joined path from)) (quote ()))))
    items))
(define (node-told?) (-> () truth) (row-tells? (text-or-empty (%sys-read "/proc/self/environ")) 0))
(define (row-tells? all at) (-> (sym int) truth)
  (if (%lt at (%byte-len all))
    (let* ((e (%find all "\x00" at)) (end (if (%lt e 0) (%byte-len all) e)))
      (if (case (%symbyte all at) ((78 81) (tells-node? (%slice all at end))) (else #f))
        #t
        (row-tells? all (%add end 1))))
    #f))
(define (tells-node? row) (-> (sym) truth)
  (if (starts? "NODE_OPTIONS=" row)
    (any? (fn (w) (not (if (%eq? w "") #t (if (starts? "--max-old-space-size=" w) #t (%eq? w "--use-openssl-ca")))))
      (tsplit (%slice row 13 (%byte-len row)) " "))
    (any? (fn (n) (starts? n row))
      (quote ("QUENCH_WORKER_FD=" "QUENCH_MISSING=" "NODE_CHANNEL_FD=" "NODE_V8_COVERAGE=")))))
(define (node-program start parse engine)
  (let* ((whole (fn (src path goal) (parse src "unit" goal)))
         (booted (ready-with! start (node-booted (ready-run start) (fn () (engine (quote ()))) whole))))
    (begin (heap-packed (fn () (node-asked booted parse engine (linked-program) (kept-names)))) (heap-held))))
(define (node-asked booted parse engine p names)
  (cond
    ((not (%null? p)) (run-linked p))
    ((pair? names)
     (let ((r
             (js-run-with booted (run-program booted) (fn () (begin (host-ask (quote keep) (%cdr names)) (quote ()))))))
       (begin (heap-packed (heap-held)) (heap-held))))
    (else
      (let ((q (cut-asked)))
        (if (%null? q)
          (ran (asked (fn (policy args) (node-started booted parse engine policy))))
          (cut-ready q no-needs))))))
(define (node-started booted parse engine policy)
  (node-main (engine-in booted (fn () (engine (heat-by policy "+")))) parse
    (if (%null? policy) policy (hot-heat policy))))
(let ((js-start (begin (heap-saved!) (Ready (js-ready js-parser-fn (quote ()))))) (js-engine wasm-engine-fn))
  (if (first-is? (%sys-args) "node")
    (node-program js-start js-parser-fn js-engine)
    (let ((go (fn (policy args) (js-args js-start policy js-parser-fn js-engine args))))
      (begin
        (heap-packed
          (fn ()
            (begin
              (ready-as! js-start js-parser-fn (cut-names))
              (run-main go (fn () (js-needs (ready-run js-start)))))))
        (heap-held)))))
