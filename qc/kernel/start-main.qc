(define (started) (-> () int)
  (begin
    (more-room)
    (pipes-quiet!)
    (match (given (given-args))
      ((Given args file ext)
       (if (if (%null? file) #f (%eq? ext "img"))
         (let ((own (os-file file TO-READ)))
           (if (%lt own 0)
             (quit (%symcat file (%symcat ": " (os-error own))))
             (mapped launcher-file (Span own 0 (size-of own) 0) (rest-of args) nothing-first said)))
         (packed-start args file ext))))))
(define (packed-start args file ext) (-> ((seq sym) (or nil sym) sym) int)
  (let* ((fd (launcher-file)) (exe (fn () fd)) (span (entry-in fd (index-of fd (size-of fd)) ext 0)))
    (if (%null? span)
      (if (%null? file)
        (quit "usage: quench [--no-jit] FILE [ARGS...]")
        (quit (%symcat "this quench has no program for ." (%symcat ext " files"))))
      (match span
        ((Span _ _ _ alone)
         (cond
           ((%eq alone 1) (mapped exe span (alone-args args) nothing-first said))
           ((starts-with? ext "aot-") (mapped exe span (rest-of args) nothing-first said))
           (else
             (let ((sp (initial-stack)))
               (mapped exe span args nothing-first
                 (fn (w apply) (let ((v (value-of w apply))) (if (%eq? v ASKS-NODE) (as-node sp) (told v)))))))))))))
(started)
