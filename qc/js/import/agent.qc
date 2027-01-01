;; The upstream event loop owns timers, cooperative agents and wait queues.
;; Use monotonic milliseconds for deadlines, keeping Date.now on wall time.
(apart (rt-ag-now) (/ (rt-timestamp 1) 1000000))

;; Only wait for time. Never pass a guest descriptor or buffer to poll.
;; js-loop.qc encodes timer-only entries with the NEVER descriptor.
(apart (rt-sys-poll b n ms)
  (if (not (u< ms 30001)) (rt-unsupported "timer outside 0..30000 ms"))
  (let (step (x-POLL-BYTES))
    (rt-check (= (rt-byte-len b) (* n step)))
    (rec go (i 0)
      (if (< i n)
        (if (= (rt-get32 b (* i step)) (& (x-NEVER) 0xffffffff))
          (go (+ i 1)) (rt-unsupported "file descriptor polling")))))
  (if ms (rt-check (= (rt-timer-wait ms) 0))) 0)
