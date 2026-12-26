(class textencoder nil _ this-encoder)
(class textdecoder nil _ this-decoder)
(data (Port (class messageport this-port))
  (Port (other (or JSObject nil) port-other) (due (seq JSValue) port-due) (wait (or Wait nil) port-wait)))
(define (install-web r g) (-> (Realm JSObject) JSObject)
  (begin
    (def-data g "global" g 7)
    (def-builtins-in r g
      (list
        (bi1 "queueMicrotask" 1 this-any arg-any
          (fn (t f)
            (if (callable? f)
              (begin (pm-enqueue r (fn () (js-call f (quote ()) (quote ())))) (quote ()))
              (throw-type (quote not-callable)))))))
    (made-class r g "TextEncoder"
      (list
        (bi1 "encode" 1 this-encoder arg-any
          (fn (o v)
            (bytes-object r (kind-proto r (kind-named (quote Uint8))) (utf8-of (if (nullish? v) "" (to-string v)))))))
      (fn (p args) (mkobj p (quote textencoder) (quote ()))))
    (made-class r g "TextDecoder"
      (list
        (bi1 "decode" 1 this-decoder arg-any
          (fn (o v)
            (if (nullish? v)
              ""
              (if (cls? v (quote typed))
                (utf8-text (chunk-bytes v (quote ()) #f))
                (throw-type (quote incompatible-receiver)))))))
      (fn (p args)
        (if (if (nullish? (first args)) #t (utf8-name? (sp-lower (to-string (first args)))))
          (mkobj p (quote textdecoder) (quote ()))
          (throw-type (quote unsupported-encoding)))))
    (install-ports r g)
    (def-data g "crypto" (crypto-made r) 5)
    g))
(define (made-class r g name rows make)
  (-> (Realm JSObject sym (seq Builtin) (-> (JSObject (seq JSValue)) JSObject)) JSObject)
  (let ((P (def-builtins-in r (plain-object-in r) rows)))
    (begin
      (def-data P SYM-TOSTRINGTAG name 4)
      (def-data P "encoding" "utf-8" 5)
      (ctor g name 0 P
        (fn (this args nt) (if (%null? nt) (throw-type (quote not-constructor)) (make (proto-from nt P) args))))
      P)))
(define (utf8-of s) (-> (sym) sym) (if (%eq (str-ascii? s) 1) s (utf8-bytes-of-text s)))
(define (port-pair! a b) (-> ((class messageport) (class messageport)) int)
  (changes a b)
  (begin (put-field! Port other a b) (put-field! Port other b a) 0))
(define (port-due! p vs t) (-> (Port (seq JSValue) (or Wait nil)) int)
  (changes p)
  (begin (put-field! Port due p vs) (put-field! Port wait p t) 0))
(define (port-cut! p) (-> (Port) int)
  (changes p)
  (begin (put-field! Port other p (quote ())) (put-field! Port due p (quote ())) 0))
(define (port-send r from v) (-> (Realm (class messageport) JSValue) JSValue)
  (let ((to (port-other from)))
    (cond
      ((obj? v) (throw-type (quote unsupported)))
      ((cls? to (quote messageport))
       (let* ((p to) (w (cur-world)) (t (port-wait p)))
         (begin
           (port-due! p (%cons v (port-due p))
             (if (%null? t) (wait-new w NEVER 0 (ag-now) (fn (got) (port-fire r w to))) t))
           (quote ()))))
      (else (quote ())))))
(define (port-fire r w to) (-> (Realm World (class messageport)) int)
  (let* ((p to) (vs (rev (port-due p))) (t (port-wait p)))
    (begin
      (if (%null? t) 0 (wait-drop! w t))
      (port-due! p (quote ()) (quote ()))
      (each
        (fn (v)
          (let ((f (js-get to "onmessage")) (e (plain-object-in r)))
            (begin
              (def-data e "data" v 7)
              (def-data e "target" to 7)
              (if (callable? f) (js-call f to (list1 e)) (quote ()))
              (drain w))))
        vs)
      0)))
(define (install-ports r g) (-> (Realm JSObject) JSObject)
  (let* ((P
           (def-builtins-in r (plain-object-in r)
             (list (bi1 "postMessage" 1 this-port arg-any (fn (o v) (port-send r o v)))
               (bi0 "start" 0 this-port (fn (o) (quote ())))
               (bi0 "close" 0 this-port (fn (o) (begin (port-cut! o) (quote ())))))))
         (new (fn () (Port P (quote ()) (quote ()) (quote ())))))
    (made-class r g "MessageChannel" (quote ())
      (fn (p args)
        (let ((o (object-from p)) (a (new)) (b (new)))
          (begin (port-pair! a b) (def-data o "port1" a 7) (def-data o "port2" b 7) o))))))
(define (random-bytes n) (-> (int) sym)
  (let ((b (%bytes-new n)))
    (if
      (%eq (%sys-call (cond ((%eq MACHINE ARM) 278) ((%eq MACHINE MAC) 500) (else 318)) (list b n 0))
        (if (%eq MACHINE MAC) 0 n))
      b
      (throw-type (quote unsupported)))))
(define (crypto-made r) (-> (Realm) JSObject)
  (def-builtins-in r (plain-object-in r)
    (list (bi1 "getRandomValues" 1 this-any arg-any (fn (t v) (bytes-filled v)))
      (bi1 "randomFillSync" 1 this-any arg-any (fn (t v) (bytes-filled v)))
      (bi0 "randomUUID" 0 this-any (fn (t) (uuid-text (random-bytes 16)))))))
(define (bytes-filled v) (-> (JSValue) JSValue)
  (if (cls? v (quote typed))
    (begin (bytes-random v 0 (%mul (ty-len v) (kind-size (ty-kind v)))) v)
    (throw-type (quote incompatible-receiver))))
(define (bytes-random v at n) (-> ((class typed) int int) int)
  (if (%le n at)
    0
    (let* ((part (min-int 256 (%sub n at))) (s (random-bytes part)))
      (begin (bytes-put (ty-bytes v) (%add (ty-off v) at) s 0 part) (bytes-random v (%add at part) n)))))
(define (bytes-put b at s i n) (-> (sym int sym int int) int)
  (if (%lt i n) (begin (ty-wr-uint b (%add at i) 1 (%symbyte s i)) (bytes-put b at s (%add i 1) n)) 0))
(define (uuid-text b) (-> (sym) sym)
  (%symbytes
    (concat-map
      (fn (i)
        (let* ((c (%symbyte b i))
               (x (cond ((%eq i 6) (%or 64 (%and c 15))) ((%eq i 8) (%or 128 (%and c 63))) (else c)))
               (two (list (digit-char (%div x 16)) (digit-char (%and x 15)))))
          (case i ((4 6 8 10) (%cons 45 two)) (else two))))
      (quote (0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15)))))
