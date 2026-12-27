(define (lua-args st policy args)
  (if (if (%null? args) #f (%eq? (%car args) "-e"))
    (let ((rest (%cdr args)))
      (if (%null? rest) (lua-file st policy #f rest) (lua-file st policy (%car rest) (%cdr rest))))
    (lua-file st policy #f args)))
(define (lua-file st policy pre argv)
  (in-file argv "[-e CODE] FILE.lua [ARGS...]"
    (fn (file src more)
      (let ((source
              (fn ()
                ((%load st S-PARSE)
                 (if pre (%symcat pre (%symcat " " (no-shebang src))) (no-shebang src))
                 file
                 (quote script)))))
        (if (%null? policy) (lua-cold st source more) (lua-warm st (hot-heat policy) source more))))))
(let ((lua-ready (begin (heap-saved!) (program-ready lua-parser-fn))))
  (let ((go (fn (policy args) (begin (heap-small!) (heap-pace! 1 2097152) (lua-args lua-ready policy args)))))
    (begin (heap-packed (fn () (run-main go (fn () (lua-needs lua-ready))))) (heap-held))))
