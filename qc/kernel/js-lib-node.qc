(define (built-in-made r name) (-> (Realm sym) JSObject)
  (case name
    ((http) (http-made r))
    ((fs) (fs-made r))
    ((env) (env-made r))
    ((path) (path-made r))
    ((crypto) (crypto-made r))
    ((readline) (readline-made r))
    (else (to-object (js-get (%load r (R-GLOBAL)) "process")))))
(define (built-in-module r spec) (-> (Realm sym) JSObject)
  (let* ((w (cur-world)) (name (built-in-name spec)) (had (assoc-name name (%load w (W-BUILT-INS)))))
    (if had (%cdr had) (built-in-keep w name (built-in-made r name)))))
(define (built-in-keep w name m) (-> (World sym JSObject) JSObject)
  (changes w)
  (begin (%store w (W-BUILT-INS) (%cons (%cons name m) (%load w (W-BUILT-INS)))) m))
(define (with-default m) (-> (JSObject) JSObject)
  (let ((o (object-from m)))
    (begin (each (fn (k) (def-data o k (js-get m k) 7)) (own-keys m)) (def-data o "default" m 7) o)))
(define (coded-error r code text) (-> (Realm sym sym) JSObject)
  (let ((e (make-error (%load r (R-ERRP)) text))) (begin (def-data e "code" code 7) e)))
(define (fs-made r) (-> (Realm) JSObject)
  (def-builtins-in r (plain-object-in r)
    (list
      (bi2 "readFileSync" 2 this-any arg-any arg-any
        (fn (t path how)
          (let ((coding (if (obj? how) (js-get how "encoding") how)))
            (if (int? path)
              (file-read r (fd-bytes path) (arg-str path) coding)
              (let ((p (path-given r path))) (file-read r (%sys-read p) p coding))))))
      (bi1 "existsSync" 1 this-any arg-str (fn (t p) (if (%null? (folder-names p)) (not (%null? (%sys-read p))) #t)))
      (bi1 "readdirSync" 1 this-any arg-str
        (fn (t p)
          (let ((names (folder-names p)))
            (if (%null? names) (file-error r 2 "ENOENT" "no such file or directory" "scandir" p) (mkarray names)))))
      (bi2 "writeFileSync" 2 this-any arg-str arg-str (fn (t p s) (file-wrote r (%sys-write p s)))))))
(define (path-given r v) (-> (Realm JSValue) sym)
  (cond
    ((str? v) (to-string v))
    ((if (obj? v) (not (callable? v)) #f) (arg-str v))
    (else
      (let ((e
              (make-error (%load r (R-TYPEERRP))
                (%symcat "The \"path\" argument must be of type string or an instance of Buffer or URL. Received "
                  (received v)))))
        (begin (def-data e "code" "ERR_INVALID_ARG_TYPE" 7) (js-throw e))))))
(define (received v) (-> (JSValue) sym)
  (cond
    ((nullish? v) (to-string v))
    ((callable? v) (%symcat "function " (to-string (js-get v "name"))))
    (else (tjoin (list "type " (js-typeof v) " (" (log-text v) ")") EMPTY))))
(define (file-error r no code why what path) (-> (Realm int sym sym sym (or sym nil)) never)
  (let ((e
          (make-error (%load r (R-ERRP))
            (tjoin (if (%null? path) (list code ": " why ", " what) (list code ": " why ", " what " '" path "'"))
              EMPTY))))
    (begin
      (def-data e "errno" (%sub 0 no) 7)
      (def-data e "code" code 7)
      (def-data e "syscall" what 7)
      (if (%null? path) 0 (begin (def-data e "path" path 7) 0))
      (js-throw e))))
(define (file-failed r path) (-> (Realm sym) never)
  (let ((fd (os-open path (OsNo 0 0 0) 0)))
    (case fd
      ((-13) (file-error r 13 "EACCES" "permission denied" "open" path))
      ((-20) (file-error r 20 "ENOTDIR" "not a directory" "open" path))
      (else
        (cond
          ((%eq fd (if ON-MAC -62 -40))
           (file-error r (if ON-MAC 62 40) "ELOOP" "too many symbolic links encountered" "open" path))
          ((%lt fd 0) (file-error r 2 "ENOENT" "no such file or directory" "open" path))
          (else
            (begin
              (os-call OS-CLOSE (list fd))
              (file-error r 21 "EISDIR" "illegal operation on a directory" "read" (quote ())))))))))
(define (fd-bytes fd) (-> (int) sym) (fd-parts fd (%bytes-new 65536) (quote ())))
(define (fd-parts fd b got) (-> (int sym (seq sym)) sym)
  (let ((n (os-call (OsNo 0 63 3) (list fd b 65536))))
    (if (%lt n 1) (%symbytes (rev got)) (fd-parts fd b (%cons (tsub b 0 n) got)))))
(define (file-wrote r e) (-> (Realm (or sym int nil)) JSValue)
  (if (sym? e) (throw-error (%load r (R-ERRP)) e) (quote ())))
(define (file-read r s path coding) (-> (Realm (or sym nil) sym JSValue) JSValue)
  (begin
    (cond
      ((%null? s) (file-failed r path))
      ((nullish? coding) (bytes-object r (kind-proto r (kind-named (quote Uint8))) s))
      ((utf8-name? (sp-lower (to-string coding))) (utf8-text s))
      (else (throw-type (quote unsupported-encoding))))))
(define (env-made r) (-> (Realm) JSObject)
  (let ((env (plain-object-in r)))
    (begin
      (each
        (fn (row)
          (let ((at (tfind row "=" 0)))
            (if (%lt 0 at)
              (def-data env (utf8-text (tsub row 0 at)) (utf8-text (tsub row (%add at 1) (tlen row))) 7)
              env)))
        (environment))
      env)))
(define (environment) (-> () (seq sym)) (os-env-list))
