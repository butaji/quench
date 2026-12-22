; The quench binary's JS entry: `quench FILE.js` reads the script, parses it with the JS front end (bound
; as js-parser-fn by the image) as a module when its name ends in .mjs or a second argument says `module`,
; and runs it. The value is the script's output text, or (error . MESSAGE).
(define (ends-mjs? s) (let ((n (%byte-len s))) (if (< n 4) #f (%eq? (%symbytes (list (%symbyte s (- n 4)) (%symbyte s (- n 3)) (%symbyte s (- n 2)) (%symbyte s (- n 1)))) ".mjs"))))
(define (quench-js parse)
  (let ((argv (%cdr (%sys-args))))
    (let ((file (%car argv)) (src (%sys-read (%car argv))))
      (if (%null? src) (%cons (quote error) (%symcat "cannot open " file))
          (let ((goal (if (if (ends-mjs? file) #t (if (%null? (%cdr argv)) #f (%eq? (%car (%cdr argv)) (quote module)))) (quote module) (quote script))))
            (let ((tree (parse (str-codes src 0) (str-codes file 0) goal)))
              (if (if (%eq? (%kind tree) (quote list)) (%eq? (%car tree) (quote error)) #f) tree
                  (js-run-p parse tree))))))))
(quench-js js-parser-fn)
