(define (started) (-> () int)
  (let ((act (%bytes-new 32)))
    (begin
      (more-room)
      (%put64 act 0 1)
      (%syscall SYS-SIGACTION 13 (os-text act) 0 8 0)
      (match (given (given-args))
        ((Given args file ext)
         (let* ((fd (os-file "/proc/self/exe" TO-READ))
                (span (if (%eq? ext "img") (quote ()) (entry-in fd (index-of fd (size-of fd)) ext 0))))
           (if (%null? span)
             (cond
               ((%null? file) (quit "usage: quench [--no-jit] FILE [ARGS...]"))
               ((%eq? ext "img")
                (let ((own (os-file file TO-READ)))
                  (if (%lt own 0)
                    (quit (%symcat file (%symcat ": " (os-error own))))
                    (mapped fd (Span own 0 (size-of own) 0) (rest-of args) said))))
               (else (quit (%symcat "this quench has no program for ." (%symcat ext " files")))))
             (match span
               ((Span _ _ _ alone)
                (cond
                  ((%eq alone 1)
                   (mapped fd span (if (%null? args) args (%cons (%car args) (%cons "" (%cdr args)))) said))
                  ((starts-with? ext "aot-") (mapped fd span (rest-of args) said))
                  (else
                    (let ((sp (gc-st S-SPARE)))
                      (mapped fd span args
                        (fn (w apply)
                          (let ((v (value-of w apply))) (if (%eq? v ASKS-NODE) (as-node sp) (told v)))))))))))))))))
(started)
