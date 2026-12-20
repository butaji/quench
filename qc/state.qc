; state.qc: state = memo { f(events) }. State is never stored beside the facts it comes from: an
; input cell holds a fact; a memo is a function of cells, its result cached with the cells it read;
; a defstate is the fold of its step over its event log, kept as the fold's running value.
;
; - An input is a table whose "val" holds the value and whose slot HIST holds its history (below).
;   (read! frame x) reads an input or a memo; a memo's function is given its read frame, and each
;   read! records x in that frame, as a value passed explicitly. A nil frame records nothing.
; - A memo's "val" is its cached result. Computing it registers, for each cell its frame read, a
;   dependency in the VM's one registry (vm/depend.rs, the depend! primitive): a write to that cell
;   rebinds the memo's "val" to nil, and the rebinding is itself a write to the memo, so the memos
;   that read it are dirtied in turn. Dirtying is pushed and exact (only readers of the written
;   cell); recomputing is pulled and lazy: a read of a dirty memo misses (__index) and recomputes,
;   so any number of writes before a read cost one recomputation.
; - A hit is (peek m), one field load: no flag, no epoch, no check.
; - Writes go to the guest's tables with heap-set (prims.qc). write! and emit! read no frame, so
;   they take none: a cell's state is its own record, not the dynamic extent of a computation.
;
; VM-DEPEND is the VM's depend! primitive, captured before mix's prelude rebinds the name.

(define VM-DEPEND (global-get "depend!"))

; A cell's or memo's history lives in its integer slot HIST: a write to a holder's string keys
; invalidates the dependents watching it (depend.rs), and a history update must not.
(define HIST 1)
(define (history x) (get x HIST))

(define (input v)
  (let ((c (record-of (list "val" v))))
    (heap-set c HIST (fresh-history))
    c))
(define (peek x) (get x "val"))
(define (registrations x) (get (history x) "registrations"))

; A read records x in the frame, unless x is demoted or a volatile memo: then the computation is
; volatile (its result is not cached, so it depends on nothing).
(define (read! frame x)
  (let ((v (peek x)))
    ; A memo miss can discover volatility while computing (through a demoted child). Inspect after
    ; the actual read so this frame cannot cache a parent based on a volatile child.
    (if frame
        (let ((mt (getmetatable x)))
          (if (or (demoted? x) (and mt (get mt "volatile")))
              (heap-set frame "volatile" #t)
              (heap-set frame (+ (len frame) 1) x))))
    v))

; An input's new value: its readers are dirtied (the VM pushes it), whether or not it changed.
(define (write! x v)
  (heap-set x HIST (strike (history x)))
  (heap-set x "val" v))

; A memo's function lives in its metatable, whose __index is the miss.
(define (memo f)
  (let ((m (table)))
    (heap-set m HIST (fresh-history))
    (setmetatable m (record-of (list "__index" recompute! "f" f "recomputes" 0 "volatile" #f)))
    m))

(define (recomputes m) (get (getmetatable m) "recomputes"))

; A miss: f run with a fresh read frame, its result cached with a dependency on each cell it read,
; or, when the computation was volatile, returned uncached.
(define (recompute! m k)
  (let ((frame (list)) (mt (getmetatable m)))
    (let ((v ((get mt "f") frame)) (volatile (if (get frame "volatile") #t #f)))
      (heap-set mt "recomputes" (+ (get mt "recomputes") 1))
      (heap-set mt "volatile" volatile)
      (if (not volatile) (do (heap-set m "val" v) (depend-all! frame m)))
      v)))

(define (depend-all! frame m) (depend-from! frame m 1))

(define (depend-from! frame m i)
  (if (<= i (len frame))
      (let ((x (get frame i)))
        (VM-DEPEND x "val" m "val" nil)
        (heap-set x HIST (registered (history x)))
        (depend-from! frame m (+ i 1)))
      nil))

; ---- demotion: backpressure on a fact that will not stay stable ----
;
; Each cell's history (in its slot HIST, so keeping it writes nothing the cell's readers watch): its
; writes, whether a memo registered on it since the last one, its registrations, its strikes
; (writes that undid a registration, in a row), the write count its demotion lasts until, and its
; next backoff. After demote-strikes strikes the cell is demoted for a backoff that doubles each
; time: memos reading it are volatile meanwhile, so its writes re-specialize nothing; then it is
; stable again. A history is a value: each event returns the next one.

(define (fresh-history)
  (record-of (list "writes" 0 "registrations" 0 "registered" #f "strikes" 0 "until" 0 "backoff" (budget-limit "demote-backoff"))))

(define (demoted? x) (let ((h (history x))) (< (get h "writes") (get h "until"))))

(define (registered h)
  (assoc (assoc h "registered" #t) "registrations" (+ (get h "registrations") 1)))

(define (strike h)
  (let ((writes (+ (get h "writes") 1)) (strikes (if (get h "registered") (+ (get h "strikes") 1) 0)))
    (let ((h1 (assoc (assoc (assoc h "writes" writes) "registered" #f) "strikes" strikes)))
      (if (>= strikes (budget-limit "demote-strikes"))
          (assoc (assoc (assoc h1 "until" (+ writes (get h "backoff"))) "backoff" (* 2 (get h "backoff"))) "strikes" 0)
          h1))))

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
    (heap-set s "events" (list))
    (heap-set s "alg" (record-of (list "prim" "event-id" "seq-unit" init "seq-cat" step)))
    s))

(define (emit! s e)
  (heap-set (get s "events") (+ (len (get s "events")) 1) e)
  (write! s ((global-get (get (get s "alg") "seq-cat")) (peek s) e)))

(define (replay s) (hylo (get s "alg") LOG s nil))

; An event: ("event" type field...).
(define (event type a b) (list "event" type a b))
