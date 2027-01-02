;; CommonJS require is available only while compiling a .cjs entry.
(def (js-cjs-name? (s val))
  (let (n (str-len s)) (and (>= n 4) (str-same (str-part s (- n 4) 4) (str-text ".cjs")))))
(room NODE-CJS-ENABLED 8)
(room NODE-CJS-TOP-REQUIRE 8)
(def (js-node-enabled?) (!= (load8 NODE-CJS-ENABLED 0) 0))
(def (js-node-require-name? (s val)) (and (= (str-len s) 7) (str-same s (str-text "require"))))
(def (js-node-enable) (store8 NODE-CJS-ENABLED 0 1))
(def (js-node-needed?) (or (program-says? "require") (program-says? "eval") (!= (load8 NODE-CJS-TOP-REQUIRE 0) 0)))
(def (js-node-activate) (do (name-said (name-of "require")) (name-asked (name-of "require"))))
;; This is shared with the imported Node frontend. Only path.resolve/relative
;; or explicit Node mode reaches the host-specific cwd lookup.
(def (os-cwd)
  (let (buf (fresh 4096)) (if (os-cwd-fill buf) buf 0)))
;; R-BINDINGS integer keys are OWN-TEXTS row numbers, which start at zero and
;; stop below MOST-OWN-TEXT. Name keys are separately tagged. Keep the private
;; CJS closure in a negative integer slot of this already traced table.
(def NODE-CJS-PRIVATE-KEY -4096)
(closed (js-node-install (f val) (self val) (closure val)) val
  (do (raw-set (loadv ROOTS R-BINDINGS) (int-word NODE-CJS-PRIVATE-KEY) closure) closure))
(closed (js-node-require-function) val
  (integer-get (loadv ROOTS R-BINDINGS) (int-word NODE-CJS-PRIVATE-KEY)))
(closed (js-node-cache (f val) (self val)) val (new-table))
(closed (js-node-require (f val) (self val) (cache val) (spec val)) val
  (let (name (if (str? spec) spec
          (let (e (js-error-object (loadv ROOTS R-TYPE-ERROR-PROTO) (str-text "The \"id\" argument must be of type string.")))
            (do (raw-set e (name-of "name") (str-text "NodeRequireTypeError")) (thrown e))))
        e (js-error-object (loadv ROOTS R-ERROR-PROTO)
            (str-join (str-text "Cannot find module '") (str-join name (str-text "'")))))
    (do (raw-set e (name-of "name") (str-text "NodeModuleNotFound")) (thrown e))))
(def (js-path-text (l val) i name) val
  (let (x (lua-pick l i))
    (if (str? x) (flat x)
      (thrown (js-error-object (loadv ROOTS R-TYPE-ERROR-PROTO)
        (str-join (str-text "The \"path\"") (str-join (str-text ".") (str-join (str-text name) (str-text " argument must be of type string")))))))))
;; Collapse empty and dot components, and resolve parent components without going above an absolute root.
(closed (js-path-normalized (s val)) val
  (let (n (str-len s) absolute (and (> n 0) (= (str-byte s 0) '/')) trailing (and (> n 0) (= (str-byte s (- n 1)) '/'))
        parts (fixed-list (+ n 1)))
    (rec scan (i 0 used 0)
      (if (>= i n)
        (let (out (str-room (+ n 1))) (store4 out 8 0)
          (if absolute (append-byte out '/'))
          (rec emit (j 0) (if (< j used) (do (if (and absolute (= j 0)) 0 (and (> j 0) (append-byte out '/'))) (append-all out (list-at parts j)) (emit (+ j 1)))))
          (let (r (text-done out) r (if (and (= (str-len r) 0) (not absolute)) (str-text ".") r))
            (if (and trailing (> (str-len r) 0) (!= (str-byte r (- (str-len r) 1)) '/')) (str-join r (str-text "/")) r)))
        (let (end (rec far (j i) (if (and (< j n) (!= (str-byte s j) '/')) (far (+ j 1)) j))
              part (str-part s i (- end i)) used
              (if (= (str-len part) 0) used
                (says? part ".") used
                (says? part "..")
                  (if (and (> used 0) (not (says? (list-at parts (- used 1)) ".."))) (- used 1)
                    absolute used
                    (do (list-put parts used part) (+ used 1)))
                (do (list-put parts used part) (+ used 1))))
          (scan (+ end 1) used))))))
(apart (js-path-normalize (f val) (l val)) val (js-path-normalized (js-path-text l 1 "normalize")))
(apart (js-path-join (f val) (l val)) val
  (let (out (text-buffer) n (list-count l))
    (rec go (i 1 used 0)
      (if (>= i n) (js-path-normalized (text-done out))
        (let (s (js-path-text l i "join"))
          (if (= (str-len s) 0) (go (+ i 1) used)
            (do (if used (append-byte out '/')) (append-all out s) (go (+ i 1) 1))))))))
(apart (js-path-is-absolute (f val) (l val)) val
  (let (s (js-path-text l 1 "isAbsolute")) (lua-bool (and (> (str-len s) 0) (= (str-byte s 0) '/')))))
(apart (js-path-dirname (f val) (l val)) val
  (let (s (js-path-text l 1 "dirname") n (str-len s)
        end (rec trim (k n) (if (and (> k 1) (= (str-byte s (- k 1)) '/')) (trim (- k 1)) k))
        slash (rec find (i (- end 1)) (if (< i 0) i (= (str-byte s i) '/') i (find (- i 1)))))
    (if (< slash 0) (str-text ".") (= slash 0) (str-text "/") (str-part s 0 slash))))
(closed (js-path-base (s val) (suffix val)) val
  (let (n (str-len s)
        end (rec trim (k n) (if (and (> k 0) (= (str-byte s (- k 1)) '/')) (trim (- k 1)) k))
        start (rec find (i (- end 1)) (if (< i 0) 0 (= (str-byte s i) '/') (+ i 1) (find (- i 1))))
        base (str-part s start (- end start))
        suffix (if (= suffix 0) (val 0) suffix))
    (if (and suffix (> (str-len suffix) 0) (>= (str-len base) (str-len suffix))
             (str-same (str-part base (- (str-len base) (str-len suffix)) (str-len suffix)) suffix))
      (str-part base 0 (- (str-len base) (str-len suffix))) base)))
(apart (js-path-basename (f val) (l val)) val
  (let (s (js-path-text l 1 "basename") x (lua-pick l 2) suffix (if (= x 0) (val 0) (js-path-text (list-2 (val 0) x) 1 "basename")))
    (js-path-base s suffix)))
(closed (js-path-extension (s val)) val
  (let (base (js-path-base s (val 0)) n (str-len base)
        dot (rec find (i (- n 1)) (if (< i 0) i (= (str-byte base i) '.') i (find (- i 1)))))
    (if (or (< dot 0) (= dot 0) (and (= dot (- n 1)) (str-same base (str-text "..")))) (str-text "")
      (= dot (- n 1)) (str-part base dot 1)
      (str-part base dot (- n dot)))))
(apart (js-path-extname (f val) (l val)) val (js-path-extension (js-path-text l 1 "extname")))
(apart (js-path-parse (f val) (l val)) val
  (let (s (js-path-text l 1 "parse") n (str-len s)
        root (if (and (> n 0) (= (str-byte s 0) '/')) (str-text "/") (str-text ""))
        end (rec trim (k n) (if (and (> k 1) (= (str-byte s (- k 1)) '/')) (trim (- k 1)) k))
        clean (str-part s 0 end)
        slash (rec find (i (- end 1)) (if (< i 0) i (= (str-byte clean i) '/') i (find (- i 1))))
        dir (if (< slash 0) (str-text "") (= slash 0) (str-text "/") (str-part clean 0 slash))
        base (js-path-base s (val 0)) ext (js-path-extension s)
        name (str-part base 0 (- (str-len base) (str-len ext))) out (js-instance (loadv ROOTS R-OBJECT-PROTO) (val 0)))
    (do (raw-set out (name-of "root") root) (raw-set out (name-of "dir") dir)
        (raw-set out (name-of "base") base) (raw-set out (name-of "ext") ext)
        (raw-set out (name-of "name") name) out)))
(apart (js-path-format (f val) (l val)) val
  (let (o (lua-pick l 1))
    (if (not (table? o)) (thrown (js-error-object (loadv ROOTS R-TYPE-ERROR-PROTO) (str-text "The \"pathObject\" argument must be of type object."))))
    (let (dir (js-read o (name-of "dir"))
          dir (if (js-truth-of dir) dir (js-read o (name-of "root")))
          base (js-read o (name-of "base")))
      (let (base (if (js-truth-of base) base
                   (let (name (js-read o (name-of "name")) ext (js-read o (name-of "ext")))
                     (str-join (if (js-truth-of name) (js-text name 0) (str-text ""))
                               (if (js-truth-of ext) (js-text ext 0) (str-text ""))))))
        (let (b (if (js-truth-of base) (js-text base 0) (str-text "")))
          (if (not (js-truth-of dir)) b
            (let (d (js-text dir 0))
              (if (= dir (js-read o (name-of "root"))) (str-join d b)
                (str-join d (str-join (str-text "/") b))))))))))
;; The host primitive is reached only by resolve/relative, so ordinary JS and
;; path methods that do not need an absolute base do not read the process cwd.
(closed (js-path-current-dir) val
  (do (only-at-run)
    (let (buf (os-cwd))
      (if (= buf 0)
        (thrown (js-error-object (loadv ROOTS R-ERROR-PROTO) (str-text "The current working directory is unavailable.")))
        (let (cwd (c-text buf))
          (if (or (= (str-len cwd) 0) (!= (str-byte cwd 0) '/'))
            (thrown (js-error-object (loadv ROOTS R-ERROR-PROTO) (str-text "The current working directory is unavailable.")))
            cwd))))))
(closed (js-path-resolved-single (s val) (cwd val)) val
  (let (whole (if (and (> (str-len s) 0) (= (str-byte s 0) '/')) s
                (if (= (str-len s) 0) cwd (str-join cwd (str-join (str-text "/") s))))
        p (js-path-normalized whole) n (str-len p))
    (if (and (> n 1) (= (str-byte p (- n 1)) '/')) (str-part p 0 (- n 1)) p)))
(apart (js-path-resolve (f val) (l val)) val
  (let (n (list-count l) paths (fixed-list n))
    (rec read (i 1)
      (if (< i n) (do (list-put paths (- i 1) (js-path-text l i "resolve")) (read (+ i 1)))
        (let (paths (list-counts paths (- n 1)) cwd (js-path-current-dir))
          (rec walk (i (- n 2) tail (str-text "") absolute 0)
            (if (or (< i 0) absolute) (js-path-resolved-single tail cwd)
              (let (s (list-at paths i) size (str-len s)
                    tail (if (= size 0) tail (= (str-len tail) 0) s (str-join s (str-join (str-text "/") tail)) )
                    absolute (and (> size 0) (= (str-byte s 0) '/')))
                (walk (- i 1) tail absolute)))))))))
(closed (js-path-parts (s val)) val
  (let (n (str-len s) parts (fixed-list n))
    (rec scan (i 0 start 0 used 0)
      (if (>= i n)
        (let (used (if (< start n) (do (list-put parts used (str-part s start (- n start))) (+ used 1)) used))
          (list-counts parts used))
        (= (str-byte s i) '/')
          (let (used (if (< start i) (do (list-put parts used (str-part s start (- i start))) (+ used 1)) used))
            (scan (+ i 1) (+ i 1) used))
        (scan (+ i 1) start used)))))
(closed (js-path-between (a val) (b val) (from val) (to val)) val
  (let (na (list-count a) nb (list-count b)
        common (rec same (i 0) (if (and (< i na) (< i nb) (str-same (list-at a i) (list-at b i))) (same (+ i 1)) i))
        out (str-room (+ (* 3 (+ (str-len from) (str-len to))) 1)))
    (do (store4 out 8 0)
      (rec up (i common used 0)
        (if (< i na) (do (if used (append-byte out '/')) (append-all out (str-text "..")) (up (+ i 1) 1))
          (rec down (j common used used)
            (if (< j nb) (do (if used (append-byte out '/')) (append-all out (list-at b j)) (down (+ j 1) 1))
              (text-done out))))))))
(apart (js-path-relative (f val) (l val)) val
  (let (from (js-path-text l 1 "relative") to (js-path-text l 2 "relative")
        from-absolute (and (> (str-len from) 0) (= (str-byte from 0) '/'))
        to-absolute (and (> (str-len to) 0) (= (str-byte to 0) '/'))
        cwd (if (and from-absolute to-absolute) 0 (js-path-current-dir))
        a (js-path-parts (js-path-resolved-single from cwd))
        b (js-path-parts (js-path-resolved-single to cwd)))
    (js-path-between a b from to)))

;; Native Node host APIs: node:process, node:fs, node:http (Darwin BSD syscalls, kqueue, HTTP/1.1 keep-alive).

(closed (js-process-env (f val) (self val)) val
  (let (env (new-table) sp (do (only-at-run) (load8 STACK-TOP 0)))
    (rec go (p (+ sp 16 (* 8 (load8 sp 0))))
      (let (e (load8 p 0))
        (if (= e 0) env
          (let (eq (rec find (i 0)
                     (let (c (load1 (+ e i) 0))
                       (if (= c 0) -1 (= c '=') i (find (+ i 1))))))
            (if (> eq 0)
              (let (k (named (utf8-text e eq)) v (c-text (+ e eq 1)))
                (raw-set env k v)))
            (go (+ p 8))))))))

(closed (js-fs-read-sync (f val) (self val) (path val) (enc val)) val
  (let (p (path-of (js-text path 0)) fd (do (only-at-run) (sys 2 (+ (int p) BYTES) 0 0)))
    (if (< fd 0)
      (thrown (js-error-object (loadv ROOTS R-ERROR-PROTO) (str-join (str-text "ENOENT: cannot open ") (js-text path 0))))
      (let (size (sys 8 fd 0 2))
        (sys 8 fd 0 0)
        (if (< size 0) (do (sys 3 fd) (thrown (js-error-object (loadv ROOTS R-ERROR-PROTO) (str-text "readFileSync: lseek failed"))))
          (let (utf8 (and (str? enc) (or (says? enc "utf8") (says? enc "utf-8"))))
            (if utf8
              (let (s (str-room (max size 1))
                    n (rec rd (at 0)
                        (if (>= at size) at
                          (let (r (sys 0 fd (+ (int s) BYTES at) (- size at)))
                            (if (<= r 0) at (rd (+ at r)))))))
                (sys 3 fd)
                (store4 s 8 n)
                (text-done s))
              (let (buf (js-new-array-buffer size)
                    ptr (js-buffer-bytes buf)
                    n (rec rd (at 0)
                        (if (>= at size) at
                          (let (r (sys 0 fd (+ ptr at) (- size at)))
                            (if (<= r 0) at (rd (+ at r)))))))
                (sys 3 fd)
                (js-uint8-of buf)))))))))

(def (js-new-array-buffer n) val
  (let (b (str-room (max n 1)))
    (store4 b 8 n)
    b))

(def (js-buffer-bytes (b val)) (+ (int b) BYTES))

(def (js-uint8-of (b val)) val
  (let (raw (js-raw-buffer-new (str-len b)))
    (copy (js-typed-bytes raw) (+ (int b) BYTES) (str-len b))
    raw))

(def (js-raw-buffer-new n) val
  (let (t (new-table) backing (word-block K-BYTES n))
    (raw-set t (name-of "\s#bytes") backing)
    (raw-set t (name-of "byteLength") (int-word n))
    (raw-set t (name-of "length") (int-word n))
    t))

(def (js-typed-bytes (t val)) (+ (address (raw-get t (name-of "\s#bytes"))) BYTES))

;; Fast HTTP/1.1 keep-alive server using kqueue (Darwin) / direct BSD sockets.
(def HTTP-IN-CAP 65536)
(def HTTP-OUT-CAP 262144)
(def HTTP-MAX-CONNS 128)
(def HTTP-MAX-HDRS 32)
(room HTTP-IN HTTP-IN-CAP)
(room HTTP-OUT HTTP-OUT-CAP)
(room HTTP-ADDR 16)
(room HTTP-OPT 8)
(room HTTP-KEV 1024)
(room HTTP-CHG 64)
(room HTTP-TS 16)
(def HTTP-MAX-HDR-BYTES 8192)
(room HTTP-STATE 64)
;; HTTP-STATE offsets: 0=fd, 8=status, 16=hdr-bytes, 24=keep-alive, 40=has-sent
(room HTTP-HDR-BUF HTTP-MAX-HDR-BYTES)

(def (http-ascii-lower c) (if (and (>= c 'A') (<= c 'Z')) (+ c 32) c))
(def (http-write-cstr dst p n) (do (copy dst p n) (+ dst n)))
(def (http-write-lit dst text) (let (n (load8 text 0)) (do (copy dst (+ text 8) n) (+ dst n))))
(def (http-write-int dst v)
  (if (u< v 10000)
    (if (< v 10) (do (store1 dst 0 (+ '0' v)) (+ dst 1))
      (< v 100) (let (q (/ v 10)) (do (store1 dst 0 (+ '0' q)) (store1 dst 1 (+ '0' (- v (* q 10)))) (+ dst 2)))
      (< v 1000) (let (q (/ v 10) t (/ q 10)) (do (store1 dst 0 (+ '0' t)) (store1 dst 1 (+ '0' (- q (* t 10)))) (store1 dst 2 (+ '0' (- v (* q 10)))) (+ dst 3)))
      (let (q (/ v 10) t (/ q 10) h (/ t 10))
        (do (store1 dst 0 (+ '0' h)) (store1 dst 1 (+ '0' (- t (* h 10)))) (store1 dst 2 (+ '0' (- q (* t 10)))) (store1 dst 3 (+ '0' (- v (* q 10)))) (+ dst 4))))
    (let (buf (fresh 24) end (+ buf 24))
      (let (from (rec put (x v p end)
                   (if (= x 0) p
                     (let (q (/ x 10) r (- x (* q 10)))
                       (do (store1 p -1 (+ '0' r)) (put q (- p 1)))))))
        (let (n (- end from)) (do (copy dst from n) (+ dst n)))))))

(def (http-status-line status)
  (case status
    200 "HTTP/1.1 200 OK\r\n"
    304 "HTTP/1.1 304 Not Modified\r\n"
    400 "HTTP/1.1 400 Bad Request\r\n"
    404 "HTTP/1.1 404 Not Found\r\n"
    405 "HTTP/1.1 405 Method Not Allowed\r\n"
    500 "HTTP/1.1 500 Internal Server Error\r\n"
    501 "HTTP/1.1 501 Not Implemented\r\n"
    "HTTP/1.1 200 OK\r\n"))

(def (http-kevent-add kq fd)
  (store8 HTTP-CHG 0 fd)
  (store2 HTTP-CHG 8 -1)     ; EVFILT_READ
  (store2 HTTP-CHG 10 5)     ; EV_ADD | EV_ENABLE
  (store4 HTTP-CHG 12 0)
  (store8 HTTP-CHG 16 0)
  (store8 HTTP-CHG 24 0)
  (sys 363 kq HTTP-CHG 1 0 0 0))

(def (http-kevent-del kq fd)
  (store8 HTTP-CHG 0 fd)
  (store2 HTTP-CHG 8 -1)     ; EVFILT_READ
  (store2 HTTP-CHG 10 2)     ; EV_DELETE
  (store4 HTTP-CHG 12 0)
  (store8 HTTP-CHG 16 0)
  (store8 HTTP-CHG 24 0)
  (sys 363 kq HTTP-CHG 1 0 0 0))

(def (http-write-all fd p n)
  (rec go (at 0)
    (if (>= at n) 1
      (let (r (sys 1 fd (+ p at) (- n at)))
        (if (> r 0) (go (+ at r))
          (= r -35) (go at)
          0)))))

(closed (js-http-set-header (f val) (self val) (k val) (v val)) val
  (let (off (load8 HTTP-STATE 16)
        ks (flat (js-text k 0)) vs (flat (js-text v 0))
        kn (str-len ks) vn (str-len vs)
        need (+ off kn vn 4))
    (if (<= need HTTP-MAX-HDR-BYTES)
      (let (p (http-write-cstr (+ HTTP-HDR-BUF off) (+ (int ks) BYTES) kn)
            p (http-write-lit p ": ")
            p (http-write-cstr p (+ (int vs) BYTES) vn)
            p (http-write-lit p "\r\n"))
        (store8 HTTP-STATE 16 (- p HTTP-HDR-BUF))))
    self))

(closed (js-http-end (f val) (self val) (body val)) val
  (let (fd (load8 HTTP-STATE 0)
        st-val (raw-get self (name-of "statusCode"))
        status (if (int? st-val) (int-of st-val) 200)
        hbytes (load8 HTTP-STATE 16)
        keep (load8 HTTP-STATE 24)
        is-str (str? body)
        bs (if is-str (flat body)
             (= body 0) (empty-str)
             (and (table? body) (raw-get body (name-of "\s#bytes"))) (val 0)
             (flat (js-text body 0)))
        blen (if (= bs 0) (int-of (raw-get body (name-of "byteLength"))) (str-len bs))
        bptr (if (= bs 0) (+ (address (raw-get body (name-of "\s#bytes"))) BYTES) (+ (int bs) BYTES))
        o (http-write-lit HTTP-OUT (http-status-line status))
        o (if (> hbytes 0) (http-write-cstr o HTTP-HDR-BUF hbytes) o)
        o (http-write-lit o "Content-Length: ")
        o (http-write-int o blen)
        o (http-write-lit o (if keep "\r\nConnection: keep-alive\r\n\r\n" "\r\nConnection: close\r\n\r\n"))
        total (+ (- o HTTP-OUT) blen))
    (if (<= total HTTP-OUT-CAP)
      (do (if (> blen 0) (copy o bptr blen))
          (http-write-all fd HTTP-OUT total))
      (do (http-write-all fd HTTP-OUT (- o HTTP-OUT))
          (if (> blen 0) (http-write-all fd bptr blen))))
    (store8 HTTP-STATE 40 1)
    self))

(closed (js-http-set-enc (f val) (self val) (enc val)) val self)

(closed (js-http-on (f val) (self val) (ev val) (cb val)) val
  (if (says? ev "data")
    (if (load8 HTTP-STATE 56)
      (let (b (raw-get self (name-of "\s#body")))
        (if (and (str? b) (> (str-len b) 0)) (lua-call-2 cb (val 0) b))))
    (says? ev "end")
      (lua-call-1 cb (val 0)))
  self)

(closed (http-find-crlfcrlf p n)
  (rec go (i 0)
    (if (> (+ i 4) n) -1
      (and (= (load1 p i) 13) (= (load1 p (+ i 1)) 10) (= (load1 p (+ i 2)) 13) (= (load1 p (+ i 3)) 10))
        i
      (go (+ i 1)))))

(def (http-is-ignored-hdr? p i len)
  (let (c0 (http-ascii-lower (load1 p i)))
    (if (and (= len 4) (= c0 'h'))
      (and (= (http-ascii-lower (load1 p (+ i 1))) 'o') (= (http-ascii-lower (load1 p (+ i 2))) 's') (= (http-ascii-lower (load1 p (+ i 3))) 't'))
      (and (= len 10) (= c0 'u'))
        (= (http-ascii-lower (load1 p (+ i 1))) 's')
      (and (= len 6) (= c0 'a'))
        (= (http-ascii-lower (load1 p (+ i 1))) 'c')
      (and (= len 15) (= c0 'a'))
        (= (http-ascii-lower (load1 p (+ i 1))) 'c')
      0)))

(closed (http-handle-req fd p n (handler val) (ctx val))
  (let (hdr-end (http-find-crlfcrlf p n))
    (if (< hdr-end 0) 0
      (let (req (stay-at ctx 0)
            res (stay-at ctx 1)
            hdrs (stay-at ctx 2)
            m-get (stay-at ctx 3)
            m-post (stay-at ctx 4)
            m-head (stay-at ctx 5)
            m-end (rec fm (i 0) (if (or (>= i hdr-end) (= (load1 p i) ' ')) i (fm (+ i 1))))
            u-start (+ m-end 1)
            u-end (rec fu (i u-start) (if (or (>= i hdr-end) (= (load1 p i) ' ')) i (fu (+ i 1))))
            u-len (- u-end u-start)
            u-ascii (rec ua (i u-start) (if (>= i u-end) 1 (>= (load1 p i) 128) 0 (ua (+ i 1))))
            method (if (and (= m-end 3) (= (load1 p 0) 'G') (= (load1 p 1) 'E') (= (load1 p 2) 'T')) m-get
                     (and (= m-end 4) (= (load1 p 0) 'P') (= (load1 p 1) 'O') (= (load1 p 2) 'S') (= (load1 p 3) 'T')) m-post
                     (and (= m-end 4) (= (load1 p 0) 'H') (= (load1 p 1) 'E') (= (load1 p 2) 'A') (= (load1 p 3) 'D')) m-head
                     (utf8-text p m-end))
            url (if u-ascii
                  (let (s (str-room u-len)) (do (if (> u-len 0) (copy (+ (int s) BYTES) (+ p u-start) u-len)) s))
                  (utf8-text (+ p u-start) u-len))
            has-hdr (load8 HTTP-STATE 48)
            cur-hdrs (if has-hdr (new-table) hdrs)
            line0 (rec nl (i u-end) (if (or (>= i hdr-end) (= (load1 p i) 10)) (+ i 1) (nl (+ i 1))))
            clen-and-any (rec parse-h (i line0 cl 0 any 0)
                   (if (>= i hdr-end) (| (<< any 32) cl)
                     (let (col (rec fc (j i) (if (or (>= j hdr-end) (= (load1 p j) ':')) j (fc (+ j 1)))))
                       (if (>= col hdr-end) (| (<< any 32) cl)
                         (let (klen (min (- col i) 255)
                               ve (rec ev (j (+ col 1)) (if (or (>= j hdr-end) (= (load1 p j) 13) (= (load1 p j) 10)) j (ev (+ j 1))))
                               next-i (if (and (< ve hdr-end) (= (load1 p ve) 13)) (+ ve 2) (+ ve 1)))
                           (if (or (http-is-ignored-hdr? p i klen)
                                   (and (= klen 10) (= (http-ascii-lower (load1 p i)) 'c') (= (http-ascii-lower (load1 p (+ i 1))) 'o')))
                             (parse-h next-i cl any)
                             (let (kbuf (fresh 256)
                                   _ (rec lk (q 0) (if (< q klen) (do (store1 kbuf q (http-ascii-lower (load1 p (+ i q)))) (lk (+ q 1)))))
                                   key (named (utf8-text kbuf klen))
                                   vs (rec sv (j (+ col 1)) (if (and (< j ve) (or (= (load1 p j) ' ') (= (load1 p j) 9))) (sv (+ j 1)) j))
                                   val-s (utf8-text (+ p vs) (- ve vs))
                                   ncl (if (says? key "content-length") (js-integer (js-parse-int (val 0) (val 0) val-s (int-word 10))) cl))
                               (raw-set cur-hdrs key val-s)
                               (parse-h next-i ncl 1))))))))
            clen (& clen-and-any 0xffffffff)
            any-hdr (>> clen-and-any 32)
            body-off (+ hdr-end 4)
            body-avail (- n body-off)
            body-str (if (and (> clen 0) (>= body-avail clen)) (utf8-text (+ p body-off) clen) (empty-str)))
        (if (or has-hdr any-hdr) (raw-set req (stay-at ctx 8) cur-hdrs))
        (store8 HTTP-STATE 48 any-hdr)
        (raw-set req (stay-at ctx 6) method)
        (raw-set req (stay-at ctx 7) url)
        (raw-set req (stay-at ctx 9) body-str)
        (raw-set res (stay-at ctx 10) (int-word 200))
        (store8 HTTP-STATE 0 fd)
        (store8 HTTP-STATE 16 0)
        (store8 HTTP-STATE 24 1)
        (store8 HTTP-STATE 40 0)
        (store8 HTTP-STATE 56 (> clen 0))
        (lua-call-3 handler (val 0) req res)
        (if (= (load8 HTTP-STATE 40) 0) (js-http-end (val 0) res (empty-str)))
        1))))

(closed (js-http-listen (f val) (self val) (port-val val) (handler val)) val
  (only-at-run)
  (let (port (js-integer port-val)
        lfd (sys 41 2 1 0))   ; socket(AF_INET, SOCK_STREAM, 0)
    (if (< lfd 0) (thrown (js-error-object (loadv ROOTS R-ERROR-PROTO) (str-text "http: socket() failed"))))
    (store4 HTTP-OPT 0 1)
    (sys 54 lfd 0xffff 4 HTTP-OPT 4)   ; SO_REUSEADDR
    (store1 HTTP-ADDR 0 16)            ; sin_len
    (store1 HTTP-ADDR 1 2)             ; AF_INET
    (store1 HTTP-ADDR 2 (>> port 8))
    (store1 HTTP-ADDR 3 (& port 255))
    (store4 HTTP-ADDR 4 0x0100007f)    ; 127.0.0.1
    (store8 HTTP-ADDR 8 0)
    (if (< (sys 49 lfd HTTP-ADDR 16) 0)
      (do (sys 3 lfd) (thrown (js-error-object (loadv ROOTS R-ERROR-PROTO) (str-text "http: bind() failed")))))
    (if (< (sys 50 lfd 128) 0)
      (do (sys 3 lfd) (thrown (js-error-object (loadv ROOTS R-ERROR-PROTO) (str-text "http: listen() failed")))))
    (let (fl (sys 72 lfd 3 0)) (sys 72 lfd 4 (| fl 4)))   ; O_NONBLOCK
    (let (kq (sys 362)
          req (new-table)
          res (new-table)
          hdrs (new-table)
          ctx (stay-room 11))
      (raw-set req (name-of "headers") hdrs)
      (raw-set req (name-of "setEncoding") (make-closure js-http-set-enc 0 0))
      (raw-set req (name-of "on") (make-closure js-http-on 0 0))
      (raw-set res (name-of "setHeader") (make-closure js-http-set-header 0 0))
      (raw-set res (name-of "end") (make-closure js-http-end 0 0))
      (stay-put ctx 0 req)
      (stay-put ctx 1 res)
      (stay-put ctx 2 hdrs)
      (stay-put ctx 3 (str-text "GET"))
      (stay-put ctx 4 (str-text "POST"))
      (stay-put ctx 5 (str-text "HEAD"))
      (stay-put ctx 6 (name-of "method"))
      (stay-put ctx 7 (name-of "url"))
      (stay-put ctx 8 (name-of "headers"))
      (stay-put ctx 9 (name-of "\s#body"))
      (stay-put ctx 10 (name-of "statusCode"))
      (store8 HTTP-STATE 48 0)
      (http-kevent-add kq lfd)
      (rec loop ()
        (let (nev (sys 363 kq 0 0 HTTP-KEV 32 0))
          (if (> nev 0)
            (rec evs (i 0)
              (if (< i nev)
                (let (ev-fd (load8 HTTP-KEV (<< i 5)))
                  (if (= ev-fd lfd)
                    (rec acc ()
                      (let (cfd (sys 43 lfd 0 0))
                        (if (>= cfd 0)
                          (do (store4 HTTP-OPT 0 1)
                              (sys 54 cfd 6 1 HTTP-OPT 4)   ; TCP_NODELAY
                              (let (fl (sys 72 cfd 3 0)) (sys 72 cfd 4 (| fl 4)))
                              (http-kevent-add kq cfd)
                              (acc)))))
                    (let (nr (sys 0 ev-fd HTTP-IN (- HTTP-IN-CAP 1)))
                      (if (> nr 0)
                        (do (store1 HTTP-IN nr 0)
                            (http-handle-req ev-fd HTTP-IN nr handler ctx))
                        (<= nr 0)
                          (if (!= nr -35)
                            (do (http-kevent-del kq ev-fd) (sys 3 ev-fd))))))
                  (evs (+ i 1))))))
          (loop))))
    self))
