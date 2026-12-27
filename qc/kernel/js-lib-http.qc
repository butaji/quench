(data (Incoming (class httprequest this-request))
  (Incoming (body sym incoming-body) (texts bool incoming-texts) (flows bool incoming-flows)
    (asleep bool incoming-asleep) (over bool incoming-over) (came bool incoming-came)
    (waits (or (class promise) nil) incoming-waits)))
(data Kit
  (Kit (realm Realm) (server JSObject) (request JSObject) (reply JSObject) (socket JSObject)
    (chunk JSObject kit-chunk)))
(define (filled o t vs) (-> (JSObject JSObject (seq JSValue)) JSObject)
  (begin (obj-slots-put o (slots-list vs)) (obj-shape-put o (%load t T-SHAPE)) o))
(define (template proto names) (-> (JSObject (seq sym)) JSObject)
  (let ((t (mkobj proto (quote object) (quote ())))) (begin (each (fn (n) (def-data t n (quote ()) 7)) names) t)))
(define REQUEST-NAMES
  (quote ("method" "url" "httpVersion" "httpVersionMajor" "httpVersionMinor" "headers" "rawHeaders" "complete"
           "destroyed" "socket")))
(define REPLY-NAMES (quote ("statusCode" "statusMessage" "req" "sendDate" "socket")))
(define SOCKET-NAMES (quote ("remoteAddress" "remotePort" "encrypted")))
(define (kit-made r) (-> (Realm) Kit)
  (let ((new (fn (proto rows) (def-builtins-in r (object-from proto) rows))) (none (fn (o name) 0)))
    (let* ((OP0 (%load r (R-OBJP)))
           (SP (new OP0 (app (event-rows none) (server-rows r))))
           (OP (new OP0 (app (event-rows none) (reply-rows r))))
           (CP
             (new (kind-proto r (kind-named (quote Uint8)))
               (list (Builtin "toString" 0 (listed (fn (this args nt) (utf8-text (chunk-bytes this (quote ()) #f))))))))
           (IP (new OP0 (request-rows r CP))))
      (begin
        (def-getters SP
          (list
            (Builtin "listening" 0
              (listed (fn (this args nt) (js-bool (not (%null? (server-wait (this-server this))))))))))
        (def-getters OP (reply-getters))
        (def-getters IP
          (list (seen "readable" (fn (this) (js-bool (not (incoming-over (this-request this))))))
            (seen "connection" (fn (this) (js-get (this-request this) "socket")))))
        (def-data IP SYM-ASYNCITER
          (native-fn-in r "[Symbol.asyncIterator]" 0 (fn (this n a b c nt) (request-chunks r CP (this-request this))))
          5)
        (Kit r SP (template IP REQUEST-NAMES) (template OP REPLY-NAMES)
          (template (def-getters (new OP0 (app (event-rows none) (socket-rows))) (socket-getters)) SOCKET-NAMES) CP)))))
(define (seen name look) (-> (sym (-> (JSValue) JSValue)) Builtin)
  (Builtin name 0 (listed (fn (this args nt) (look this)))))
(define (socket-open? v) (-> (JSValue) bool) (wait-live? (conn-wait (this-socket v))))
(define (socket-rows) (-> () (seq Builtin))
  (%cons (bi0 "destroy" 0 this-socket (fn (o) (begin (if (socket-open? o) (conn-close (cur-world) o) 0) o)))
    (map (fn (name) (bi0 name 0 this-socket (fn (o) o)))
      (quote ("setTimeout" "setKeepAlive" "setNoDelay" "ref" "unref")))))
(define (socket-getters) (-> () (seq Builtin))
  (list (seen "readable" (fn (v) (js-bool (socket-open? v)))) (seen "writable" (fn (v) (js-bool (socket-open? v))))
    (seen "destroyed" (fn (v) (js-bool (not (socket-open? v)))))))
(define (http-made r) (-> (Realm) JSObject)
  (let ((kit (kit-made r)))
    (match kit
      ((Kit _ SP request reply _ _)
       (let* ((M (plain-object-in r)) (codes (plain-object-in r)) (serve (fn (this args nt) (server-made kit args))))
         (begin
           (each (fn (p) (def-data codes (%car p) (%cdr p) 7)) REASONS)
           (def-data M "METHODS" (mkarray-in r METHODS) 7)
           (def-data M "STATUS_CODES" codes 7)
           (def-data M "maxHeaderSize" HEAD-ROOM 7)
           (def-builtins-in r M (list (Builtin "createServer" 2 (listed serve))))
           (ctor M "Server" 2 SP serve)
           (each
             (fn (p)
               (ctor M (%car p) 1 (to-object (%load (%cdr p) 1)) (fn (this args nt) (throw-type E-NOT-CONSTRUCTOR))))
             (list (%cons "IncomingMessage" request) (%cons "ServerResponse" reply)))
           M))))))
(define (server-made kit args) (-> (Kit (seq JSValue)) JSObject)
  (match kit
    ((Kit r SP _ _ _ _)
     (let* ((w (cur-world))
            (at (self-cell))
            (self (fn () (match at ((SelfCell o _) (if (%null? o) SP o)))))
            (o (server-new SP (fn (c ask) (exchange kit (self) c ask)) (fn (what rp) (http-hears r (self) what rp))))
            (f (flat (first (if (callable? (first args)) args (rest-of args))))))
       (begin (%store at 0 o) (if (callable? f) (event-on o (quote request) f #f) o) o)))))
(define (http-hears r server what rp) (-> (Realm JSObject sym (or Reply nil)) int)
  (if (%null? rp)
    (event-soon r server (quote close) (quote ()))
    (match rp
      ((Reply _ _ _ stage _ blocked q)
       (cond
         ((%null? q) 0)
         ((%eq? what (quote drain))
          (if blocked (begin (reply-blocked! rp #f) (event-soon r rp (quote drain) (quote ()))) 0))
         (else (begin (reply-stage! rp REPLY-LOST) (request-lost r q) (event-soon r rp (quote close) (quote ())))))))))
(define (reply-blocked! rp on) (-> (Reply bool) int) (changes rp) (begin (put-field! Reply blocked rp on) 0))
(define (reply-stage! rp n) (-> (Reply int) int) (changes rp) (begin (put-field! Reply stage rp n) 0))
(define SYS-ERRORS
  (quote ((13 "EACCES" . "permission denied")
          (97 "EAFNOSUPPORT" . "address family not supported")
          (98 "EADDRINUSE" . "address already in use")
          (99 "EADDRNOTAVAIL" . "address not available")
          (24 "EMFILE" . "too many open files")
          (2 "ENOTFOUND" . "host name not found"))))
(define (listen-error r n host port) (-> (Realm int JSValue int) JSObject)
  (let* ((code (if ON-MAC (case n ((47) 97) ((48) 98) ((49) 99) (else n)) n))
         (row
           (let find-in ((rs SYS-ERRORS))
             (cond
               ((%null? rs) (%cons "EINVAL" "invalid argument"))
               ((%eq? (%car (%car rs)) code) (%cdr (%car rs)))
               (else (find-in (%cdr rs))))))
         (e
           (make-error (%load r (R-ERRP))
             (tjoin
               (list "listen " (%car row) ": " (%cdr row) " " (if (%null? host) "::" (to-string host)) ":"
                 (int-text port))
               EMPTY))))
    (begin
      (def-data e "code" (%car row) 7)
      (def-data e "errno" (%sub 0 n) 7)
      (def-data e "syscall" "listen" 7)
      (def-data e "port" port 7)
      e)))
(define (port-in v) (-> (JSValue) int)
  (let ((n (if (%null? v) 0 (to-integer v))))
    (if (int? n) (if (if (%le 0 n) (%le n 65535) #f) n (throw-range E-OUT-OF-RANGE)) (throw-range E-OUT-OF-RANGE))))
(define (server-start r o args) (-> (Realm (class httpserver) (seq JSValue)) JSValue)
  (let* ((a (flat (first args)))
         (opts (if (obj? a) (not (callable? a)) #f))
         (port (port-in (if opts (js-get a "port") (if (callable? a) (quote ()) a))))
         (b (if opts (js-get a "host") (flat (first (rest-of args)))))
         (host (if (str? b) (to-string b) (quote ()))))
    (begin
      (each (fn (x) (if (callable? x) (event-on o (quote listening) x #t) o)) args)
      (if (%null? (server-wait o))
        (let ((at (server-listen (cur-world) o host port)))
          (if (%lt (%car at) 0)
            (event-soon r o (quote error) (list1 (listen-error r (%sub 0 (%car at)) host port)))
            (begin
              (def-data o ADDRESS-KEY (server-place r host (%cdr at)) 6)
              (event-soon r o (quote listening) (quote ())))))
        (js-throw (coded-error r "ERR_SERVER_ALREADY_LISTEN" E-ALREADY-LISTENING)))
      o)))
(define ADDRESS-KEY (mk-privkey (quote address)))
(define (server-place r host port) (-> (Realm (or sym nil) int) JSObject)
  (let ((o (plain-object-in r)) (six (if (%null? host) #t (%lt -1 (tfind host ":" 0)))))
    (begin
      (def-data o "address" (cond ((%null? host) "::") ((%eq? host "localhost") "127.0.0.1") (else host)) 7)
      (def-data o "family" (if six "IPv6" "IPv4") 7)
      (def-data o "port" port 7)
      o)))
(define (server-rows r) (-> (Realm) (seq Builtin))
  (list (Builtin "listen" 0 (listed (fn (this args nt) (server-start r (this-server this) (flat-all args)))))
    (bi0 "address" 0 this-server (fn (o) (if (%null? (server-wait o)) NULL (js-get o ADDRESS-KEY))))
    (bi0 "setTimeout" 0 this-server (fn (o) o))
    (bi0 "closeIdleConnections" 0 this-server (fn (o) (begin (server-shed (cur-world) o conn-idle?) (quote ()))))
    (bi0 "closeAllConnections" 0 this-server (fn (o) (begin (server-shed (cur-world) o (fn (c) #t)) (quote ()))))
    (bi1 "close" 1 this-server arg-any
      (fn (o f) (begin (if (callable? f) (event-on o (quote close) f #t) o) (server-close (cur-world) o) o)))))
(define (exchange kit server c ask) (-> (Kit JSObject Conn Ask) int)
  (changes c)
  (match kit
    ((Kit r _ request reply socket _)
     (match ask
       ((Ask method target version fs body _)
        (let* ((wire (socket-of socket c))
               (o (Incoming (%load request 1) EMPTY #f #f #f #f #f (quote ())))
               (q
                 (filled o request
                   (list method target version (%sub (%symbyte version 0) 48) (%sub (%symbyte version 2) 48)
                     (headers-object r fs)
                     (mkarray-in r (concat-map (fn (f) (match f ((Field _ name v) (list name v)))) fs)) #false #false
                     wire)))
               (rp (Reply (%load reply 1) c ask (quote ()) REPLY-NEW #f #f q)))
          (begin
            (filled rp reply (list 200 (quote ()) q #true wire))
            (put-field! Conn reply c rp)
            (match body
              ((BodyCame _) (request-came r kit o body))
              (else (begin (put-field! Conn feeds c (fn (body) (request-came r kit o body))) 0)))
            (event-emit server (quote request) (list q rp))
            0)))))))
(define (request-lost r o) (-> (Realm JSObject) int)
  (if (if (cls? o (quote httprequest)) (incoming-over o) #t)
    0
    (begin (def-data o "destroyed" #true 7) (over! o #t) (event-soon r o (quote close) (quote ())))))
(define (request-came r kit o body) (-> (Realm Kit (class httprequest) AskBody) int)
  (changes o)
  (let ((p (incoming-waits o)))
    (begin
      (put-field! Incoming came o #t)
      (put-field! Incoming waits o (quote ()))
      (match body
        ((BodyCame s)
         (begin
           (put-field! Incoming body o s)
           (def-data o "complete" #true 7)
           (if (incoming-flows o) (pm-enqueue r (fn () (request-step r (kit-chunk kit) o))) 0)
           (if (%null? p) 0 (request-gives r (kit-chunk kit) o p))))
        (else
          (begin
            (request-lost r o)
            (if (%null? p) 0 (pm-settle p (quote rejected) (coded-error r "ECONNRESET" "aborted")))))))))
(define (socket-of t c) (-> (JSObject Conn) JSObject)
  (changes c)
  (match c
    ((Conn w _ _ _ _ _ _ _ _ _ had)
     (if had
       c
       (let ((from (peer-of (%load w 0))))
         (begin
           (obj-proto-put c (%load t 1))
           (put-field! Conn exposed c #t)
           (filled c t (list (%cdr from) (%car from) #false))))))))
(define (first-only? k) (-> (sym) bool)
  (case k
    ((age authorization content-length content-type etag expires from host if-modified-since if-unmodified-since
       last-modified location max-forwards proxy-authorization referer retry-after server user-agent)
     #t)
    (else #f)))
(define (headers-object r fs) (-> (Realm (seq Field)) JSObject)
  (let ((o (plain-object-in r)))
    (begin
      (each
        (fn (f)
          (match f
            ((Field k _ v)
             (let ((e (find o k)))
               (cond
                 ((%eq? k "set-cookie")
                  (def-data o k
                    (if (%null? e) (mkarray-in r (list1 v)) (mkarray-in r (app (iterate-list (%load e 1)) (list1 v))))
                    7))
                 ((%null? e) (def-data o k v 7))
                 ((first-only? k) e)
                 (else (def-data o k (tjoin (list (to-string (%load e 1)) v) (if (%eq? k "cookie") "; " ", ")) 7)))))))
        fs)
      o)))
(define (bytes-object r CP s) (-> (Realm JSObject sym) JSObject)
  (let* ((n (tlen s)) (b (buffer-on (%load r (R-ABP)) s)) (o (ty-make r (kind-named (quote Uint8)) b 0 n)))
    (begin (obj-proto-put o CP) o)))
(define (kind-named name) (-> (sym) Kind)
  (let find-in ((ks (ty-kinds)))
    (cond
      ((%null? ks) (throw-type E-UNSUPPORTED))
      ((%eq? (kind-base (%car ks)) name) (%car ks))
      (else (find-in (%cdr ks))))))
(define (chunk-bytes v coding whole) (-> (JSValue JSValue bool) sym)
  (cond
    ((nullish? v) EMPTY)
    ((str? v)
     (if (if (str? coding) (utf8-name? (sp-lower (to-string coding))) #t)
       (let ((s (to-string v))) (if (%eq (str-ascii? s) 1) s (utf8-bytes-of-text s)))
       (throw-type E-UNSUPPORTED-ENCODING)))
    ((cls? v (quote typed))
     (let ((n (%mul (ty-len v) (kind-size (ty-kind v)))))
       (let ((all (ty-bytes v))) (if (if whole (%eq n (tlen all)) #f) all (tsub all (ty-off v) (%add (ty-off v) n))))))
    (else (throw-type E-NOT-CHUNK))))
(define (utf8-name? s) (-> (sym) bool) (if (%eq? s "utf8") #t (bool (%eq? s "utf-8"))))
(define (utf8-bytes-of-text s) (-> (sym) sym)
  (tjoin
    (let go ((i 0) (from 0))
      (let ((c (%symbyte s i)))
        (cond
          ((%lt c 0) (list1 (tsub s from i)))
          ((if (%eq c 237) (%le 160 (%symbyte s (%add i 1))) #f)
           (let ((pair
                   (if (if (%lt (%symbyte s (%add i 1)) 176) (%eq (%symbyte s (%add i 3)) 237) #f)
                     (%le 176 (%symbyte s (%add i 4)))
                     #f)))
             (%cons (tsub s from i)
               (%cons (u16-cp-str (if pair (u16-pair (u16-cp-at-byte s i 237) (u16-cp-at-byte s (%add i 3) 237)) 65533))
                 (let ((next (%add i (if pair 6 3)))) (go next next))))))
          (else (go (%add i (utf8-width c)) from)))))
    EMPTY))
(define (request-flows r CP o) (-> (Realm JSObject JSObject) int)
  (if (cls? o (quote httprequest))
    (if (if (incoming-flows o) #t (incoming-over o))
      0
      (begin (flows! o #t) (pm-enqueue r (fn () (request-step r CP o)))))
    0))
(define (texts! d on) (-> (Incoming bool) int) (changes d) (begin (put-field! Incoming texts d on) 0))
(define (flows! d on) (-> (Incoming bool) int) (changes d) (begin (put-field! Incoming flows d on) 0))
(define (asleep! d on) (-> (Incoming bool) int) (changes d) (begin (put-field! Incoming asleep d on) 0))
(define (over! d on) (-> (Incoming bool) int) (changes d) (begin (put-field! Incoming over d on) 0))
(define (incoming-take! d) (-> (Incoming) sym)
  (changes d)
  (let ((s (incoming-body d))) (begin (put-field! Incoming body d EMPTY) s)))
(define (request-chunk r CP d s) (-> (Realm JSObject Incoming sym) JSValue)
  (if (incoming-texts d) (utf8-text s) (bytes-object r CP s)))
(define (request-step r CP o) (-> (Realm JSObject (class httprequest)) int)
  (cond
    ((not (incoming-came o)) 0)
    ((incoming-asleep o) (flows! o #f))
    ((%lt 0 (tlen (incoming-body o)))
     (begin
       (event-emit o (quote data) (list1 (request-chunk r CP o (incoming-take! o))))
       (pm-enqueue r (fn () (request-step r CP o)))))
    (else (begin (over! o #t) (event-emit o (quote end) (quote ())) (event-soon r o (quote close) (quote ()))))))
(define (request-chunks r CP o) (-> (Realm JSObject (class httprequest)) JSObject)
  (changes o)
  (def-builtins-in r (plain-object-in r)
    (list
      (bi0 "next" 0 this-any
        (fn (t)
          (let ((p (pm-in r)))
            (begin
              (if (if (incoming-came o) #t (incoming-over o)) (request-gives r CP o p) (put-field! Incoming waits o p))
              p)))))))
(define (request-gives r CP o p) (-> (Realm JSObject (class httprequest) (class promise)) int)
  (let ((s (incoming-take! o)))
    (begin
      (over! o #t)
      (pm-resolve p (if (%lt 0 (tlen s)) (iter-result (request-chunk r CP o s) #f) (iter-result (quote ()) #t))))))
(define (request-rows r CP) (-> (Realm JSObject) (seq Builtin))
  (app (event-rows (fn (o name) (if (%eq? name (quote data)) (request-flows r CP o) 0)))
    (list
      (bi1 "setEncoding" 1 this-request arg-any
        (fn (o e)
          (begin
            (if (if (str? e) (utf8-name? (sp-lower (to-string e))) (%null? e))
              (texts! o #t)
              (throw-type E-UNSUPPORTED-ENCODING))
            o)))
      (bi0 "pause" 0 this-request (fn (o) (begin (asleep! o #t) o)))
      (bi0 "resume" 0 this-request (fn (o) (begin (asleep! o #f) (request-flows r CP o) o)))
      (bi1 "pipe" 1 this-request arg-obj
        (fn (o to)
          (begin
            (event-on o (quote data) (native-in r "ondata" 1 (fn (this args nt) (js-call (js-get to "write") to args)))
              #f)
            (event-on o (quote end)
              (native-fn-in r "onend" 0 (fn (this n a b c nt) (js-call (js-get to "end") to (quote ())))) #f)
            (request-flows r CP o)
            to))))))
(define (field-text v) (-> (JSValue) sym)
  (let ((b (latin-bytes (to-string v)))) (if (if (%null? b) #f (value-bytes? b 0)) b (throw-type E-BAD-HEADER))))
(define (field-values-of v) (-> (JSValue) (seq sym))
  (if (array? v) (map field-text (iterate-list v)) (list1 (field-text v))))
(define (rows-without rows key) (-> ((seq HeadRow) sym) (seq HeadRow))
  (keep (fn (h) (match h ((HeadRow k _ _ _) (not (%eq? k key))))) rows))
(define (rows-find rows key) (-> ((seq HeadRow) sym) JSValue)
  (if (%null? rows) (quote ()) (match (%car rows) ((HeadRow k _ v _) (if (%eq? k key) v (rows-find (%cdr rows) key))))))
(define (rows-have? rows key) (-> ((seq HeadRow) sym) bool)
  (bool (any? (fn (h) (match h ((HeadRow k _ _ _) (%eq? k key)))) rows)))
(define (head-open rp what) (-> (Reply sym) int)
  (if (%eq (reply-stage rp) REPLY-NEW)
    0
    (js-throw
      (coded-error (cur-realm) "ERR_HTTP_HEADERS_SENT"
        (tjoin (list "Cannot " what " headers after they are sent to the client") EMPTY)))))
(define (rows-put! rp what rows) (-> (Reply sym (seq HeadRow)) int)
  (changes rp)
  (begin (head-open rp what) (put-field! Reply fields rp rows) 0))
(define (header-set rp name v) (-> (Reply JSValue JSValue) int)
  (let* ((n (to-string name)) (key (field-key n)))
    (if (%null? key)
      (throw-type E-BAD-HEADER)
      (rows-put! rp "set" (app (rows-without (reply-fields rp) key) (list1 (HeadRow key n v (field-values-of v))))))))
(define (header-more rp name v) (-> (Reply JSValue JSValue) int)
  (let* ((key (sp-lower (to-string name)))
         (had (rows-find (reply-fields rp) key))
         (all (fn (x) (if (array? x) (iterate-list x) (list1 x)))))
    (header-set rp name (if (%null? had) v (mkarray (app (all had) (all v)))))))
(define (status-in v) (-> (JSValue) int)
  (let ((n (to-integer v))) (if (if (int? n) (if (%le 100 n) (%le n 999) #f) #f) n (throw-range E-OUT-OF-RANGE))))
(define (row-fields h) (-> (HeadRow) (seq Field))
  (match h ((HeadRow k name v texts) (map (fn (x) (Field k name x)) (if (array? v) (field-values-of v) texts)))))
(define (bodiless? status) (-> (int) bool) (bool (if (%lt status 200) #t (if (%eq status 204) #t (%eq status 304)))))
(define (reply-head rp size) (-> (Reply int) sym)
  (changes rp)
  (match rp
    ((Reply c ask rows _ _ _ _)
     (match ask
       ((Ask method _ version _ _ _)
        (let* ((status (status-in (js-get rp "statusCode")))
               (said (js-get rp "statusMessage"))
               (fs (concat-map row-fields rows))
               (new? (%eq? version "1.1"))
               (none (if (%eq? method "HEAD") #t (bodiless? status)))
               (framed (if (rows-have? rows "content-length") #t (rows-have? rows "transfer-encoding")))
               (chunked
                 (if none #f (if framed (says? fs "transfer-encoding" "chunked") (if (%lt size 0) (bool new?) #f))))
               (stays (if (says? fs "connection" "close") #f (if (reply-stays? c) (if framed #t (bool new?)) #f)))
               (more
                 (concat-map identity
                   (list
                     (if (rows-have? rows "date")
                       (quote ())
                       (if (truthy? (js-get rp "sendDate"))
                         (list1 (Field "date" "Date" (server-date (conn-server c))))
                         (quote ())))
                     (if (rows-have? rows "connection")
                       (quote ())
                       (if stays
                         (list (Field "connection" "Connection" "keep-alive")
                           (Field "keep-alive" "Keep-Alive" "timeout=5"))
                         (list1 (Field "connection" "Connection" "close"))))
                     (cond
                       (framed (quote ()))
                       (none (quote ()))
                       (chunked (list1 (Field "transfer-encoding" "Transfer-Encoding" "chunked")))
                       ((if new? (%lt size 0) #t) (quote ()))
                       (else (list1 (Field "content-length" "Content-Length" (int-text size)))))))))
          (begin
            (put-field! Reply chunked rp chunked)
            (reply-stage! rp REPLY-SENT)
            (if stays 0 (conn-leaves! c))
            (http-head status (if (%null? said) (reason-of status) (field-text said)) (app fs more)))))))))
(define (server-date sv) (-> (Server) sym)
  (changes sv)
  (let ((now (%div (ag-now) 1000)))
    (begin
      (if (%eq now (server-at sv))
        sv
        (begin (put-field! Server at sv now) (put-field! Server date sv (date-fmt-utc (%mul now 1000))) sv))
      (match sv ((Server _ _ _ _ _ _ d) d)))))
(define (reply-stays? c) (-> (Conn) bool) (if (conn-stays c) (not (%null? (server-wait (conn-server c)))) #f))
(define (reply-body? rp) (-> (Reply) bool)
  (match rp
    ((Reply _ ask _ _ _ _ _)
     (match ask
       ((Ask method _ _ _ _ _) (if (%eq? method "HEAD") #f (not (bodiless? (status-in (js-get rp "statusCode"))))))))))
(define (reply-part rp s) (-> (Reply sym) sym)
  (cond ((not (reply-body? rp)) EMPTY) ((reply-chunked rp) (chunk-text s)) (else s)))
(define (reply-write r o v coding) (-> (Realm (class httpresponse) JSValue JSValue) bool)
  (let* ((stage (reply-stage o)) (s (if (nullish? v) (throw-type E-NOT-CHUNK) (chunk-bytes v coding #f))))
    (cond
      ((%eq stage REPLY-ENDED)
       (begin (event-soon r o (quote error) (list1 (coded-error r "ERR_STREAM_WRITE_AFTER_END" "write after end"))) #f))
      ((%eq stage REPLY-LOST) #f)
      (else
        (let* ((head (if (%eq stage REPLY-NEW) (reply-head o -1) EMPTY))
               (sent (conn-send (cur-world) (reply-conn o) (%symcat head (reply-part o s)))))
          (begin (if sent 0 (reply-blocked! o #t)) sent))))))
(define (reply-end r o args) (-> (Realm (class httpresponse) (seq JSValue)) JSObject)
  (let* ((stage (reply-stage o))
         (a (flat (first args)))
         (b (flat (first (rest-of args))))
         (s (if (callable? a) EMPTY (chunk-bytes a (if (callable? b) (quote ()) b) (bool (%eq stage REPLY-NEW))))))
    (begin
      (each (fn (x) (if (callable? x) (event-on o (quote finish) x #t) o)) args)
      (if (%lt stage REPLY-ENDED)
        (let* ((head (if (%eq stage REPLY-NEW) (reply-head o (tlen s)) EMPTY))
               (tail (if (reply-chunked o) (if (reply-body? o) LAST-CHUNK EMPTY) EMPTY)))
          (begin
            (reply-stage! o REPLY-ENDED)
            (conn-replied (cur-world) (reply-conn o)
              (let ((part (reply-part o s))) (%symcat head (if (%eq (tlen tail) 0) part (%symcat part tail)))))
            (pm-enqueue r
              (fn () (begin (event-emit o (quote finish) (quote ())) (event-emit o (quote close) (quote ())) 0)))))
        0)
      o)))
(define (reply-write-head o args) (-> ((class httpresponse) (seq JSValue)) JSObject)
  (let* ((status (status-in (first args)))
         (b (flat (first (rest-of args))))
         (hs (if (str? b) (flat (first (rest-of (rest-of args)))) b)))
    (begin
      (head-open o "write")
      (js-put o "statusCode" status #t)
      (if (str? b) (js-put o "statusMessage" b #t) b)
      (cond
        ((array? hs) (header-pairs o (iterate-list hs)))
        ((obj? hs) (each (fn (k) (if (str? k) (header-set o k (js-get hs k)) 0)) (own-keys hs)))
        (else 0))
      o)))
(define (header-pairs rp xs) (-> (Reply (seq JSValue)) int)
  (if (%null? xs)
    0
    (let ((x (%car xs)))
      (if (array? x)
        (begin (header-more rp (js-get x 0) (js-get x 1)) (header-pairs rp (%cdr xs)))
        (begin (header-more rp x (first (%cdr xs))) (header-pairs rp (rest-of (%cdr xs))))))))
(define (reply-rows r) (-> (Realm) (seq Builtin))
  (let ((fields (fn (o) (reply-fields o))) (key (fn (v) (sp-lower (to-string v)))))
    (list (bi2 "setHeader" 2 this-reply arg-any arg-any (fn (o n v) (begin (header-set o n v) o)))
      (bi2 "appendHeader" 2 this-reply arg-any arg-any (fn (o n v) (begin (header-more o n v) o)))
      (bi1 "getHeader" 1 this-reply arg-any (fn (o n) (rows-find (fields o) (key n))))
      (bi1 "hasHeader" 1 this-reply arg-any (fn (o n) (js-bool (rows-have? (fields o) (key n)))))
      (bi1 "removeHeader" 1 this-reply arg-any
        (fn (o n) (begin (rows-put! o "remove" (rows-without (fields o) (key n))) (quote ()))))
      (bi0 "getHeaderNames" 0 this-reply
        (fn (o) (mkarray-in r (map (fn (h) (match h ((HeadRow k _ _ _) k))) (fields o)))))
      (bi0 "getHeaders" 0 this-reply
        (fn (o)
          (let ((all (mkobj NULL (quote object) (quote ()))))
            (begin (each (fn (h) (match h ((HeadRow k _ v _) (def-data all k v 7)))) (fields o)) all))))
      (bi0 "flushHeaders" 0 this-reply
        (fn (o)
          (begin
            (if (%eq (reply-stage o) REPLY-NEW) (conn-send (cur-world) (reply-conn o) (reply-head o -1)) #t)
            (quote ()))))
      (Builtin "writeHead" 1 (listed (fn (this args nt) (reply-write-head (this-reply this) (flat-all args)))))
      (bi2 "write" 1 this-reply arg-any arg-any
        (fn (o v coding) (js-bool (reply-write r o v (if (callable? coding) (quote ()) coding)))))
      (Builtin "end" 0 (listed (fn (this args nt) (reply-end r (this-reply this) (flat-all args))))))))
(define (reply-getters) (-> () (seq Builtin))
  (let* ((stage (fn (v) (reply-stage (this-reply v)))) (ended (fn (v) (js-bool (%eq (stage v) REPLY-ENDED)))))
    (list (seen "headersSent" (fn (v) (js-bool (not (%eq (stage v) REPLY-NEW))))) (seen "writableEnded" ended)
      (seen "writableFinished" ended) (seen "finished" ended)
      (seen "writable" (fn (v) (js-bool (%lt (stage v) REPLY-ENDED))))
      (seen "connection" (fn (v) (js-get (this-reply v) "socket"))))))
