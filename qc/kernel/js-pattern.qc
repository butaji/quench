; js-pattern.qc: destructuring patterns and tagged templates on js.qc's core (loaded after it, like every qc/kernel/js-*.qc).

(define (cx-pattern p sc mode) (fn (env v) (throw-syntax (quote pattern-unsupported))))
(define (cx-tagged e sc) (fn (env) (throw-syntax (quote tagged-template-unsupported))))
