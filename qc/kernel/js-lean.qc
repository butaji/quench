(define UNLIKE-UTF8
  (quote ("ascii" "base64" "base64url" "binary" "buffer" "hex" "latin1" "ucs-2" "ucs2" "utf-16le" "utf16le")))
(define LEAN-EVENTS (quote ("request" "listening" "error" "close" "data" "end" "finish" "drain" "line")))
(define SERVED "%served")
(define (spelt t) (-> (Tree) sym)
  (let ((w (if (%eq? (node-tag t) (quote Str)) (word-said (kid t 1)) (word-said t)))) (if (%eq? w (quote none)) "" w)))
(define (from-elsewhere? s) (-> (Tree) truth) (case (node-tag s) ((Import ExportAll ExportFrom) #t) (else #f)))
(define (serves? items) (-> ((seq Tree)) truth)
  (let ((own (keep (fn (s) (not (from-elsewhere? s))) items)))
    (cond
      ((any? (fn (s) (if (from-elsewhere? s) (not (lean-import? s)) #f)) items) #f)
      ((match (sure-in own)
         ((Sure vars fns bad makes flats writes dyn)
          (asks-node? own (Sure vars (nm-add fns SERVED) bad makes flats writes dyn))))
       #f)
      (else
        (let ((all (concat-map whole-names items)) (makers (concat-map maker-names items)))
          (not (any? (fn (s) (beyond? all makers s)) own)))))))
(define (lean-import? s) (-> (Tree) truth)
  (let ((from (spelt (kid s 1))))
    (if (%eq? (node-tag s) (quote Import))
      (if (if (%null? (kid s 4)) (if (%eq? (kid s 3) 1) #f (not (%eq? (kid s 5) 1))) #f)
        (if (built-in? from)
          (all? (fn (sp) (if (%eq? (kid sp 3) 1) #t (mem? (spelt (kid sp 2)) (lean-names (built-in-name from)))))
            (kids-at s 2))
          (starts? "." from))
        #f)
      (starts? "." from))))
(define (whole-names s) (-> (Tree) (seq (pair sym (seq sym))))
  (if (from-built-in? s)
    (concat-map
      (fn (sp)
        (if (whole-spec? sp)
          (list1 (%cons (spelt (kid sp 1)) (lean-names (built-in-name (spelt (kid s 1))))))
          (quote ())))
      (kids-at s 2))
    (quote ())))
(define (from-built-in? s) (if (%eq? (node-tag s) (quote Import)) (built-in? (spelt (kid s 1))) #f))
(define (whole-spec? sp) (if (%eq? (kid sp 3) 1) #t (%eq? (spelt (kid sp 2)) "default")))
(define (maker-names s) (-> (Tree) (seq sym))
  (if (from-built-in? s)
    (concat-map (fn (sp) (if (%eq? (spelt (kid sp 2)) "createServer") (list1 (spelt (kid sp 1))) (quote ())))
      (kids-at s 2))
    (quote ())))
(define (beyond? all makers t) (-> ((seq (pair sym (seq sym))) (seq sym) Tree) truth)
  (let ((in (fn (x) (beyond? all makers x))))
    (cond
      ((not (pair? t)) #f)
      ((not (sym? (%car t))) (any? in t))
      (else
        (case (%car t)
          ((str extent) #f)
          ((Str) (mem? (spelt t) UNLIKE-UTF8))
          ((Meta ImportExpr With Later) #t)
          ((Ident) (let ((n (named-text t))) (if (assoc-name n all) #t (mem? n makers))))
          ((Prop PropPat PropTarget) (if (node-member? (kid t 1)) #t (any? in t)))
          ((Member) (beyond-member? all makers t))
          ((Call) (beyond-call? all makers t))
          ((Assign) (if (sets-env? (kid t 2)) #t (any? in t)))
          (else (any? in t)))))))
(define (node-member? key) (-> (Tree) truth) (node-word? (spelt key)))
(define (node-word? w) (-> (sym) truth)
  (case w
    ((_addHeaderLine _addHeaderLineDistinct _addHeaderLines _closed _connections _consuming _contentLength
       _defaultKeepAlive _destroy _dump _dumped _emitCloseIfDrained _events _eventsCount _expect_continue _finish _flush
       _flushOutput _handle _hasBody _header _headerNames _headerSent _headers _implicitHeader _keepAliveTimeout _last
       _listen2 _listeningId _maxListeners _maxRequestsPerSocket _onPendingData _read _readableState _removedConnection
       _removedContLen _removedTE _renderHeaders _send _sent100 _setupWorker _storeHeader _trailer _undestroy _unref
       _usingWorkers _workers _writeRaw aborted addTrailers allowHalfOpen asciiSlice asciiWrite assignSocket base64Slice
       base64Write base64urlSlice base64urlWrite captureStackTrace chunkedEncoding client close closed compare compose
       connectionsCheckingInterval copy cork destroy destroyed detachSocket equals errno eventLoopUtilization mark
       measure timeOrigin timerify errored eventNames getConnections getMaxListeners getRawHeaderNames headersDistinct
       headersTimeout hexSlice hexWrite highWaterMark httpAllowHalfOpen insecureHTTPParser inspect isPaused
       joinDuplicateHeaders keepAlive keepAliveInitialDelay keepAliveTimeout keepAliveTimeoutBuffer latin1Slice
       latin1Write maxHeaderSize maxHeadersCount maxRequestsOnConnectionReached maxRequestsPerSocket noDelay outputData
       outputSize pauseOnConnect prepareStackTrace prependListener prependOnceListener rawListeners rawTrailers read
       readBigInt64BE readBigInt64LE readBigUInt64BE readBigUInt64LE readBigUint64BE readBigUint64LE readDoubleBE
       readDoubleLE readFloatBE readFloatLE readInt16BE readInt16LE readInt32BE readInt32LE readInt8 readIntBE readIntLE
       readUInt16BE readUInt16LE readUInt32BE readUInt32LE readUInt8 readUIntBE readUIntLE readUint16BE readUint16LE
       readUint32BE readUint32LE readUint8 readUintBE readUintLE readableAborted readableBuffer readableDidRead
       readableEncoding readableEnded readableFlowing readableHighWaterMark readableLength readableObjectMode ref
       refresh rejectNonStandardBodyWrites requestTimeout requireHostHeader setHeaders setMaxListeners setTimeout
       shouldKeepAlive shouldUpgradeCallback stack stackTraceLimit strictContentLength swap16 swap32 swap64 syscall
       timeout trailers trailersDistinct ucs2Slice ucs2Write uncork unpipe unref upgrade useChunkedEncodingByDefault
       utf8Slice utf8Write wrap writableCorked writableHighWaterMark writableLength writableNeedDrain writableObjectMode
       writeBigInt64BE writeBigInt64LE writeBigUInt64BE writeBigUInt64LE writeBigUint64BE writeBigUint64LE writeContinue
       writeDoubleBE writeDoubleLE writeEarlyHints writeFloatBE writeFloatLE writeHeader writeInt16BE writeInt16LE
       writeInt32BE writeInt32LE writeInt8 writeIntBE writeIntLE writeProcessing writeUInt16BE writeUInt16LE
       writeUInt32BE writeUInt32LE writeUInt8 writeUIntBE writeUIntLE writeUint16BE writeUint16LE writeUint32BE
       writeUint32LE writeUint8 writeUintBE writeUintLE)
     #t)
    (else #f)))
(define (named-text t) (-> (Tree) sym) (let ((w (named-by t))) (if (%eq? w (quote none)) "" w)))
(define (sets-env? t)
  (if (head-is? t (quote Member))
    (if (%eq? (named-text (kid t 1)) "env") #t (%eq? (spelt (kid (kid t 1) 2)) "env"))
    #f))
(define (beyond-member? all makers t) (-> ((seq (pair sym (seq sym))) (seq sym) Tree) truth)
  (let* ((key (spelt (kid t 2))) (from (assoc-name (named-text (kid t 1)) all)))
    (cond
      (from (if (%eq? key "createServer") #t (not (mem? key (%cdr from)))))
      ((node-member? (kid t 2)) #t)
      (else (if (beyond? all makers (kid t 1)) #t (beyond? all makers (kid t 2)))))))
(define (beyond-call? all makers t) (-> ((seq (pair sym (seq sym))) (seq sym) Tree) truth)
  (let* ((f (kid t 1))
         (args (kids-at t 2))
         (in (fn (x) (beyond? all makers x)))
         (all-in (fn () (if (in f) #t (any? in args))))
         (key (if (head-is? f (quote Member)) (spelt (kid f 2)) "")))
    (cond
      ((server-maker? all makers f key)
       (if (one? args) (if (head-is? (%car args) (quote Object)) #t (in (%car args))) #t))
      ((case key ((on once off addListener removeListener) #t) (else #f))
       (if (if (pair? args) (mem? (spelt (%car args)) LEAN-EVENTS) #f) (all-in) #t))
      ((case key ((toString) (pair? args)) (else #f)) (if (plain-text-args? args) (all-in) #t))
      ((%eq? key "listen") (if (if (pair? args) (lean-place? (%car args)) #f) (all-in) #t))
      (else (all-in)))))
(define (server-maker? all makers f key) (-> ((seq (pair sym (seq sym))) (seq sym) Tree sym) truth)
  (if (mem? (named-text f) makers)
    #t
    (if (%eq? key "createServer") (if (assoc-name (named-text (kid f 1)) all) #t #f) #f)))
(define (plain-text-args? args)
  (if (one? args) (case (node-tag (%car args)) ((Num) #t) ((Str) (utf8-word? (spelt (%car args)))) (else #f)) #f))
(define (utf8-word? w) (if (%eq? w "utf8") #t (%eq? w "utf-8")))
(define (lean-place? t) (-> (Tree) truth)
  (case (node-tag t)
    ((Object)
     (all? (fn (p) (if (head-is? p (quote Prop)) (mem? (spelt (kid p 1)) (quote ("port" "host" "backlog"))) #f))
       (kids-at t 1)))
    ((Str) #f)
    (else #t)))
