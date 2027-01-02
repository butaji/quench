;; COROUTINES. Each has a stack of its own and a stack of values, in one block of memory. Whoever leaves one does so with `catch`: that leaves on the stack where
;; to go on. Who goes on there is a `throw` with that as the innermost catch. So machines need no more than these two for it.
(use "lua/lists.qc")
;; The object: the block that it runs in, 0 once it has ended, then whether that was by an error, and the error.
(def T-TOLD 40)                 ; what is told of it (told.qc)
(def THREAD-GUARD (<< 1 14))
(given COMING 16)               ; who goes on next; and whether the one that gives back control has failed
(def (thread-new block) val (let (o (object K-THREAD 3 48)) (do (store8 o 16 block) (store8 o T-TOLD (if (telling?) (told-block (told-word T-LIST) (told-word T-REGISTRY)) (val 0))) (store8 block T-OBJECT o) o)))
(def (block-of (t val)) (load8 t 16))
(def (threads-begin)
  (if (not (load8 THREAD 0))
    (do (store8 THREAD 0 MAIN-THREAD) (store8 THREADS 0 MAIN-THREAD) (store8 MAIN-THREAD T-STATE RUNNING) (store8 MAIN-THREAD T-BOTTOM (load8 HEAP 32)) (thread-new MAIN-THREAD) 0)))
(closed (block-mapped)
  (let (size (+ THREAD-BYTES THREAD-BYTES THREAD-GUARD THREAD-GUARD) p (sys 9 0 size 0 MAP-ANON-NORESERVE -1 0) q (+ p THREAD-GUARD))
    (if (or (map-failed? p) (map-failed? (sys 10 q (+ THREAD-BYTES THREAD-BYTES) 3))) (pointer (int (fails "not enough memory")))
      ;; Both stacks begin on one page.
      (let (b (+ q THREAD-BYTES 2048))
        (do (store8 b T-NEXT (load8 THREADS 0)) (store8 THREADS 0 b)
            ;; A collection comes the sooner for it.
            (store8 HEAP 8 (max (load8 HEAP 0) (- (load8 HEAP 8) THREAD-WORTH)))
            b)))))
(def (block-taken) (let (b (load8 FREE-THREADS 0)) (if b (do (store8 FREE-THREADS 0 (load8 b T-RESUMER)) b) (block-mapped))))
;; Leaves the running one, goes on in block TO with value V, and gives what comes back.
(closed (parked (v val)) val
  (let (from (load8 THREAD 0) to (load8 COMING 0))
    (do
      (store8 from T-RECORD (load8 (fn 0) 16)) (store8 from T-TOP (vals)) (store8 from T-RAN 1) (store8 from T-OPEN (loadv ROOTS R-OPEN))
      (store8 THREAD 0 to) (store8 HEAP 32 (load8 to T-BOTTOM)) (store8 ROOTS R-OPEN (loadv to T-OPEN)) (store8 to T-OPEN 0) (store8 (fn 0) 16 (load8 to T-RECORD))
      (throw v))))
(rare (passed-to to (v val)) val (do (store8 COMING 0 to) (store8 to T-STATE RUNNING) 
  (let (h (loadv ROOTS R-HANDLER) n (load8 HANDLING 0) r (catch parked v)) (do (handler-set h n) r))))
;; The first time somebody goes on in a new one, he does it in a copy of what `entrance` had on its stack, and never comes back from there.
(def ENTRANCE 128)
(def T-COPY-LIVED 112)       ; QC continuation function number
(closed (at-entrance (x val)) val
  (let (b (load8 COMING 0) from (load8 (fn 0) 16) to (- b (- ENTRANCE (& from 8))))
    (do (copy8 to from (- (>> ENTRANCE 3) 1))
        (store8 to CAUGHT-VALUES (load8 b T-BOTTOM))
        (store8 to T-COPY-LIVED lived)
        (store8 b T-RECORD to) x)))
(rare (entrance) val (let (l (catch at-entrance (val 0))) (if (= l 0) l (lived l))))
(closed (body-of (l val)) val (list-args (loadv (load8 THREAD 0) T-FUNCTION) l))
(closed (lived (l val)) val
  (let (b (load8 THREAD 0))
    (rec go (r (catch ends-well l))
      (let (o (loadv b T-OBJECT) back (load8 b T-RESUMER) failed (= (lua-pick r 0) FALSE) open (and failed (!= (loadv ROOTS R-OPEN) 0)))
        (do
          (handler-set (val 0) 0)
          (store8 COMING 8 failed)
          (if failed (do (store8 o 24 (val TRUE)) (store8 o 32 (caught-error r))))
          ;; After an error it waits for who closes it (`closed-down`), as what is open has to be closed in here.
          (if (and open (load8 b T-ENTRY)) (do (store8 b T-STATE FAILED) (go (passed-to back r)))
            (let (r (if open (list-2 (val FALSE) (unwound 0 (loadv o 32))) r))
              (do (store8 o 16 0) (block-free b) (passed-to back r)))))))))
(closed (ends-well (l val)) val (do (handler-set (val 0) 0) (store8 (load8 THREAD 0) T-ENTRY (load8 (fn 0) 16)) (list-with (list-1 (val TRUE)) (body-of l))))

(def (need-thread name (v val)) val (if (= (raw-kind v) K-THREAD) v (bad-argument 1 name v "thread")))
(closed (thread-made name (f val)) val
  (if (not (lua-function? f)) (bad-argument 1 name f "function")
    (do
      (only-at-run) (threads-begin)
      (let (b (block-taken))
        (do
          (store8 b T-STATE NORMAL) (store8 b T-SEEN 0) (store8 b T-OBJECT 0) (store8 b T-OPEN 0) (store8 b T-FUNCTION f)
          (store8 b T-BOTTOM (+ b THREAD-VALUES)) (store8 b T-TOP (+ b THREAD-VALUES))
          (store8 THREAD-COUNT 0 (+ (load8 THREAD-COUNT 0) 1))
          (store8 COMING 0 b) (entrance)
          (let (o (thread-new b)) (do (store8 b T-STATE SUSPENDED) o)))))))
;; 0: it can go on; else why not
(def (thread-stopped (t val)) (let (b (block-of t)) (if (or (= b 0) (= (load8 b T-STATE) FAILED)) "cannot resume dead coroutine" (= (load8 b T-STATE) SUSPENDED) (if (>= (load8 GUARDS 0) MOST-GUARDS) "C stack overflow" 0) "cannot resume non-suspended coroutine")))
(closed (goes-on (t val) (l val)) val
  (let (b (block-of t) from (load8 THREAD 0))
    (do (store8 COMING 8 0) (store8 from T-STATE NORMAL) (store8 b T-RESUMER from)
      (let (still (load8 UNYIELDING 0) deep (load8 GUARDS 0) told (loadv ROOTS R-TOLD)
            r (do (store8 UNYIELDING 0 0) (store8 GUARDS 0 (+ deep 1)) (if (telling?) (store8 ROOTS R-TOLD (loadv t T-TOLD))) (passed-to b l)))
        (do (store8 UNYIELDING 0 still) (store8 GUARDS 0 deep) (if (telling?) (store8 ROOTS R-TOLD told)) r)))))
(apart (lib-create (f val) (g val)) val (thread-made "create" g))
(apart (lib-resume (f val) (l val)) val
  (let (t (need-thread "resume" (lua-pick l 0)) why (thread-stopped t))
    (if why (list-2 (val FALSE) (str-text why))
      (let (r (goes-on t (lua-rest l 1))) (if (or (load8 COMING 8) (= (block-of t) 0)) r (list-with (list-1 (val TRUE)) r))))))
;; One that has failed in here since is no failure of this one.
(def (suspends b (v val)) val (do (store8 COMING 8 0) (store8 b T-STATE SUSPENDED) (passed-to (load8 b T-RESUMER) v)))
(apart (lib-yield (f val) (l val)) val
  (let (b (load8 THREAD 0))
    (if (or (= b 0) (= b MAIN-THREAD)) (misdone "attempt to yield from outside a coroutine")
      (or (= (load8 b T-ENTRY) 0) (load8 UNYIELDING 0)) (misdone "attempt to yield across a C-call boundary")     ; it is being closed, or a function of the library waits for what it called
      (suspends b l))))
(apart (lib-wrap (f val) (g val)) val (let (t (thread-made "wrap" g) w (make-closure (number-of (loadv f 16)) 1 1)) (do (store8 w 16 t) w)))
(apart (lib-wrapped (f val) (l val)) val
  (let (t (loadv f 16) why (thread-stopped t))
    (if why (fails why)
      (let (r (goes-on t l)) (if (load8 COMING 8) (let (e (closed-down t)) (if (str? e) (complain e) (fail e))) (= (block-of t) 0) (lua-rest r 1) r)))))
(apart (lib-costatus (f val) (t val)) val
  (let (b (block-of (need-thread "status" t))) (str-text (if (= b 0) "dead" (case (load8 b T-STATE) SUSPENDED "suspended" RUNNING "running" FAILED "dead" "normal")))))
(apart (lib-running (f val)) val (do (only-at-run) (threads-begin) (list-2 (loadv (load8 THREAD 0) T-OBJECT) (val (if (= (load8 THREAD 0) MAIN-THREAD) TRUE FALSE)))))
(apart (lib-isyieldable (f val) (t val)) val
  (let (b (if (= t 0) (load8 THREAD 0) (block-of (need-thread "isyieldable" t)))) (val (if (or (= b 0) (= b MAIN-THREAD) (and (= b (load8 THREAD 0)) (load8 UNYIELDING 0))) FALSE TRUE))))
;; Closes what is still open in one that has failed or is to end now: it goes on behind its function, as if that had thrown. Gives the error, if there is one.
(closed (closed-down (t val)) val
  (let (b (block-of t) err (loadv t 32)
        err (if (= b 0) err
              (= (loadv b T-OPEN) 0) (do (store8 t 16 0) (block-free b) err)
              (do (if (= (load8 b T-STATE) SUSPENDED) (store8 b T-RECORD (load8 b T-ENTRY)))
                  (store8 b T-ENTRY 0)
                  (if (>= (load8 GUARDS 0) MOST-GUARDS) (fails "C stack overflow"))
                  (lua-pick (goes-on t (list-2 (val FALSE) err)) 1))))
    (do (store8 t 24 0) (store8 t 32 0) err)))
(apart (lib-close (f val) (t val)) val
  (let (t (need-thread "close" t) b (block-of t) state (if b (load8 b T-STATE) SUSPENDED) failed (= (loadv t 24) TRUE))
    (if (and (!= state SUSPENDED) (!= state FAILED)) (fails (if (= state RUNNING) "cannot close a running coroutine" "cannot close a normal coroutine"))
      (let (e (closed-down t)) (if (and (= e 0) (not failed)) (val TRUE) (list-2 (val FALSE) e))))))
