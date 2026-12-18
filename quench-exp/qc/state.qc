; state.qc: state = memo { f(events) }. State is never stored beside the facts it comes from: an
; input cell holds a fact; a memo is a function of cells, its result cached with the cells it read;
; a defstate is the fold of its step over its event log, kept as the fold's running value.
;
; - An input is a table whose "val" holds the value. (read! x) reads an input or a memo and, inside
;   a memo's computation (its dynamic extent), records x as read.
; - A memo's "val" is its cached result. Computing it registers, for each cell read, a dependency
;   in the VM's one registry (vm/depend.rs, the depend! primitive): a write to that cell rebinds
;   the memo's "val" to nil, and the rebinding is itself a write to the memo, so the memos that
;   read it are dirtied in turn. Dirtying is pushed and exact (only readers of the written cell);
;   recomputing is pulled and lazy: a read of a dirty memo misses (__index) and recomputes, so any
;   number of writes before a read cost one recomputation.
; - A hit is (peek m), one field load: no flag, no epoch, no check.
;
; VM-DEPEND is the VM's depend! primitive, captured before mix's prelude rebinds the name.

(define VM-DEPEND (global-get "depend!"))
(define READS (list))
(define RECOMPUTES (table))

(define (input v) (record-of (list "val" v)))
(define (peek x) (get x "val"))

; A read inside a memo's computation records x, unless x is demoted or a volatile memo: then the
; computation is volatile (its result is not cached, so it depends on nothing).
(define (read! x)
  (let ((frame (get READS (len READS))))
    (if frame
        (if (or (demoted? x) (and (getmetatable x) (get (getmetatable x) "volatile")))
            (put! frame "volatile" #t)
            (put! frame (+ (len frame) 1) x)))
    (get x "val")))

; An input's new value: its readers are dirtied (the VM pushes it), whether or not it changed.
(define (write! x v)
  (strike! x)
  (put! x "val" v))

; A memo's function lives in its metatable, whose __index is the miss.
(define (memo f)
  (let ((m (table)))
    (setmetatable m (record-of (list "__index" recompute! "f" f)))
    m))

; A miss: f run with a fresh read frame, its result cached with a dependency on each cell it read,
; or, when the computation was volatile, returned uncached.
(define (recompute! m k)
  (let ((frame (list)))
    (put! READS (+ (len READS) 1) frame)
    (let ((v ((get (getmetatable m) "f"))) (volatile (get frame "volatile")))
      (put! READS (len READS) nil)
      (put! RECOMPUTES m (+ (or (get RECOMPUTES m) 0) 1))
      (if (not (= volatile (get (getmetatable m) "volatile"))) (put! (getmetatable m) "volatile" volatile))
      (if (not volatile) (do (rawset m "val" v) (depend-all! frame m)))
      v)))

(define (depend-all! frame m)
  (let ((i 1))
    (while (<= i (len frame))
      (VM-DEPEND (get frame i) "val" m "val" nil)
      (registered! (get frame i))
      (set! i (+ i 1)))))

; ---- demotion: backpressure on a fact that will not stay stable ----
;
; Each cell's history (beside it, so keeping it writes nothing the cell's readers watch): its
; writes, whether a memo registered on it since the last one, its strikes (writes that undid a
; registration, in a row), the write count its demotion lasts until, and its next backoff. After
; demote-strikes strikes the cell is demoted for a backoff that doubles each time: memos reading it
; are volatile meanwhile, so its writes re-specialize nothing; then it is stable again.

(define HISTORY (table))
(define REGISTRATIONS (table))

(define (history! x)
  (or (get HISTORY x)
      (let ((h (record-of (list "writes" 0 "registered" #f "strikes" 0 "until" 0 "backoff" (budget-limit "demote-backoff")))))
        (put! HISTORY x h)
        h)))

(define (demoted? x) (let ((h (get HISTORY x))) (and h (< (get h "writes") (get h "until")))))

(define (registered! x)
  (put! (history! x) "registered" #t)
  (put! REGISTRATIONS x (+ (or (get REGISTRATIONS x) 0) 1)))

(define (strike! x)
  (let ((h (history! x)))
    (put! h "writes" (+ (get h "writes") 1))
    (put! h "strikes" (if (get h "registered") (+ (get h "strikes") 1) 0))
    (put! h "registered" #f)
    (if (>= (get h "strikes") (budget-limit "demote-strikes"))
        (do (put! h "until" (+ (get h "writes") (get h "backoff")))
            (put! h "backoff" (* 2 (get h "backoff")))
            (put! h "strikes" 0)))))

; ---- defstate ----
;
; (defstate init step) is the fold of the global function `step` (state event -> state) over the
; events emitted to it, from (init). Its log is a Seq of event leaves, so replaying it is cata with
; the state's algebra; the running value is that fold kept online, one step per event.

(define (event-shape x) (if (= (get x 1) "event") "prim" "seq"))
(define (log-arity x) (len (get x "events")))
(define (log-kid x i) (get (get x "events") i))
(define (event-leaf x) x)
(define LOG (record-of '("shape" "event-shape" "arity" "log-arity" "kid" "log-kid" "leaf" "event-leaf")))
(define (event-id e ctx) e)

(define (defstate init step)
  (let ((s (input ((global-get init)))))
    (put! s "events" (list))
    (put! s "alg" (record-of (list "prim" "event-id" "seq-unit" init "seq-cat" step)))
    s))

(define (emit! s e)
  (put! (get s "events") (+ (len (get s "events")) 1) e)
  (write! s ((global-get (get (get s "alg") "seq-cat")) (peek s) e)))

(define (replay s) (hylo (get s "alg") LOG s nil))

; An event: ("event" type field...).
(define (event type a b) (list "event" type a b))
