; js-lib-dispose.qc: explicit resource management on js.qc's object model: SuppressedError, and (later) the
; DisposableStack and AsyncDisposableStack. (install-dispose g) fills the globals.

; ---- SuppressedError: an error with its error, suppressed and optional message own properties
(define SUPPERRP (mkobj ERRP (quote object) (quote ())))
(define SUPPERR-CTOR (%alloc 1))
(define (suppressed-ctor this args nt)
  (let ((o (mkobj (proto-from (if (%null? nt) (%load SUPPERR-CTOR 0) nt) SUPPERRP) (quote error) (quote ()))))
    (begin (if (%null? (arg args 2)) 0 (def-data o (quote message) (to-string (arg args 2)) 5))
           (def-data o (quote error) (arg args 0) 5)
           (def-data o (quote suppressed) (arg args 1) 5)
           o)))
(define (install-suppressed g)
  (let ((f (ctor g (quote SuppressedError) 3 SUPPERRP suppressed-ctor)))
    (begin (%store SUPPERR-CTOR 0 f) (set-proto f (js-get g (quote Error)))
           (def-data SUPPERRP (quote name) (quote SuppressedError) 5)
           (def-data SUPPERRP (quote message) EMPTY 5)
           f)))



(define (install-dispose g) (begin (install-suppressed g) g))
