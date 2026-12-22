; lua-require.qc: require and package, Lua 5.4's module system on the globals of lua.qc. LOADED is the run's
; package.loaded: _G and the library tables at first, then each module once it has loaded. A module is the
; first file of package.path (its templates with ? replaced by the module name, dots as slashes) that reads;
; it runs with its name and its file name as arguments, and its result (true when none) is kept in LOADED.

(define LOADED (quote ()))
(define LOADING (quote ()))
(define PKG-PATH "./?.lua")
(define PATH-SEP 59)
(define NAME-MARK 63)
(define DOT-CODE 46)
(define SLASH-CODE 47)
(define NEWLINE-CODE 10)
(define HASH-CODE 35)

; a library table of the globals rows (name . value) with the rows of the tables among them
(define (lib-modules rows)
  (cond ((%null? rows) (quote ()))
        ((table? (%cdr (%car rows))) (%cons (%car rows) (lib-modules (%cdr rows))))
        (else (lib-modules (%cdr rows)))))

; a file's text as Lua loads it: a first line that starts with '#' is left out, its newline kept
(define (file-chunk s)
  (if (%eq? (%symbyte s 0) HASH-CODE) (%symbytes (drop-to-newline (sym-codes s))) s))
(define (drop-to-newline cs)
  (cond ((%null? cs) cs) ((%eq? (%car cs) NEWLINE-CODE) cs) (else (drop-to-newline (%cdr cs)))))

; the parts of the code list cs between the code sep, as code lists
(define (split-codes cs sep) (split-from cs sep (quote ()) (quote ())))
(define (split-from cs sep cur parts)
  (cond ((%null? cs) (rev-onto (%cons (rev-onto cur (quote ())) parts) (quote ())))
        ((%eq? (%car cs) sep) (split-from (%cdr cs) sep (quote ()) (%cons (rev-onto cur (quote ())) parts)))
        (else (split-from (%cdr cs) sep (%cons (%car cs) cur) parts))))

; the codes of a template with each ? replaced by the codes of the module's file name
(define (fill-template tpl name)
  (cond ((%null? tpl) tpl)
        ((%eq? (%car tpl) NAME-MARK) (app name (fill-template (%cdr tpl) name)))
        (else (%cons (%car tpl) (fill-template (%cdr tpl) name)))))
(define (slashes cs)
  (if (%null? cs) cs (%cons (if (%eq? (%car cs) DOT-CODE) SLASH-CODE (%car cs)) (slashes (%cdr cs)))))

; package.path's text, or () when it is not a string
(define (package-path)
  (let ((p (get-own G (quote package))))
    (if (table? p) (let ((path (get-own p (quote path)))) (if (str? path) (sym-codes path) (quote ()))) (quote ()))))

; the first template's file that reads for the module name: (file-name text), or () when none does
(define (search-templates tpls name)
  (if (%null? tpls) (quote ())
      (let* ((file (%symbytes (fill-template (%car tpls) name))) (text (%sys-read file)))
        (if (%null? text) (search-templates (%cdr tpls) name) (list2 file text)))))
(define (search-module name)
  (search-templates (split-codes (package-path) PATH-SEP) (slashes (sym-codes name))))

; the first result of the module's chunk run with its name and file name; LOADING names the modules in
; the middle of loading (outermost last), and is restored even when the chunk raises an error
(define (run-module name file t)
  (let ((outer LOADING))
    (begin (set! LOADING (%cons name outer))
           (let ((r (protected (fn (this args) (call (chunk-fn t) (quote ()) (list2 name file))) (quote ()))))
             (begin (set! LOADING outer)
                    (if (%eq? (%car r) OK) (first (%cdr r)) (raise (%cdr r))))))))
; the module's value: its chunk's first result, else what LOADED holds for it, else true
(define (module-value name file r)
  (begin (if (%null? r) 0 (set-own LOADED name r))
         (if (%null? (get-own LOADED name)) (set-own LOADED name #t) 0)
         (list2 (get-own LOADED name) file)))
(define (load-module name found)
  (if (%null? found) (raise (%symcat (quote "module '") (%symcat name (quote "' not found"))))
      (let* ((file (%car found)) (t (PARSE (file-chunk (%car (%cdr found))) file (quote script))))
        (if (if (%eq? (%kind t) (quote list)) (%eq? (%car t) (quote error)) #f)
            (raise (%cdr t))
            (module-value name file (run-module name file t))))))

; a name among the modules being loaded
(define (loading? name xs)
  (cond ((%null? xs) #f) ((%eq? (%car xs) name) #t) (else (loading? name (%cdr xs)))))

; require NAME: LOADED's value when it holds one, else the module loaded for NAME (with its file name);
; a module that requires itself through its loading is an error, as the loop it would make has no end
(define (lib-require xs)
  (let* ((name (want-str xs 0 "require")) (hit (get-own LOADED name)))
    (cond ((truthy? hit) (list1 hit))
          ((loading? name LOADING) (raise (%symcat (quote "loop loading module '") (%symcat name (quote "'")))))
          (else (load-module name (search-module name))))))
