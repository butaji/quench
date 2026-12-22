; The quench binary's Lua entry: `quench FILE.lua ARGS...` reads the chunk, parses it with the Lua front
; end (bound as lua-parser-fn by the image), and runs it with ARGS as its `arg` strings. The value is the
; chunk's output text, or (error . MESSAGE).
(define (quench-lua parse)
  (let ((argv (%cdr (%sys-args))))
    (let ((file (%car argv)) (src (%sys-read (%car argv))))
      (if (%null? src) (%cons (quote error) (%symcat "cannot open " file))
          (let ((tree (parse (sym-codes src) (sym-codes file) (quote script))))
            (if (if (%eq? (%kind tree) (quote list)) (%eq? (%car tree) (quote error)) #f) tree
                (lua-run-p parse tree (%cdr argv))))))))
(quench-lua lua-parser-fn)
