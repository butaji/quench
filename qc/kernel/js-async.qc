; js-async.qc: promises, the job queue, async functions and async iteration on js.qc's core (loaded after it, like every qc/kernel/js-*.qc).

(define (run-jobs) 0)
(define (async-start thunk) (throw-syntax (quote async-unsupported)))
(define (await-value v) (throw-syntax (quote await-unsupported)))
(define (get-async-iterator v) (throw-syntax (quote async-iteration-unsupported)))
