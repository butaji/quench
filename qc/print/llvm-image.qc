(use "print/llvm-linux.qc")
(use "print/llvm-darwin.qc")
(def IR-HEAD-LINUX "target triple = \"x86_64-pc-linux-gnu\"

declare ptr @mmap(ptr, i64, i32, i32, i32, i64)
declare void @llvm.memcpy.p0.p0.i64(ptr, ptr, i64, i1 immarg)
@top = internal global i64 0
@base = internal constant i64 ")
(def IR-HEAD-DARWIN "target triple = \"arm64-apple-darwin\"

declare ptr @mmap(ptr, i64, i32, i32, i32, i64)
declare void @llvm.memcpy.p0.p0.i64(ptr, ptr, i64, i1 immarg)
@top = internal global i64 0
@base = internal constant i64 ")
;; An indirect call reads the function's code slot just as the native image does.
(def IR-ENTRY "
define internal ptr @entry(i64 %n) {
  %b = load i64, ptr @base
  %off = mul i64 %n, ")
(def IR-MAIN-HEAD-LINUX "
define i32 @main(i32 %argc, ptr %argv, ptr %env) {
  %b = load i64, ptr @base
  %p = inttoptr i64 %b to ptr
  %area = call ptr @mmap(ptr %p, i64 4294967296, i32 3, i32 16418, i32 -1, i64 0)")
(def IR-MAIN-HEAD-DARWIN "
define i32 @main(i32 %argc, ptr %argv, ptr %env) {
  %b = load i64, ptr @base
  %p = inttoptr i64 %b to ptr
  %area = call ptr @mmap(ptr %p, i64 4294967296, i32 3, i32 4114, i32 -1, i64 0)")
(def IR-MAIN "
  %ok = icmp eq ptr %p, %area
  br i1 %ok, label %count, label %failed
failed:
  ret i32 125
count:
  %n = phi i64 [ 0, %0 ], [ %next, %count ]
  %next = add i64 %n, 1
  %at = getelementptr ptr, ptr %env, i64 %n
  %e = load ptr, ptr %at
  %done = icmp eq ptr %e, null
  br i1 %done, label %start, label %count
start:
  %argc64 = zext i32 %argc to i64
  %args = add i64 %argc64, 1
  %both = add i64 %args, %next
  %length = add i64 %both, 1
  %sp = alloca i64, i64 %length, align 16
  store i64 %argc64, ptr %sp
  %a = getelementptr i64, ptr %sp, i64 1
  %v = getelementptr i64, ptr %a, i64 %args
  %ab = mul i64 %args, 8
  %eb = mul i64 %next, 8
  call void @llvm.memcpy.p0.p0.i64(ptr %a, ptr %argv, i64 %ab, i1 false)
  call void @llvm.memcpy.p0.p0.i64(ptr %v, ptr %env, i64 %eb, i1 false)
  %stack = ptrtoint ptr %sp to i64
  store i64 ")
;; All original addresses stay valid. The native image visitor chooses the live
;; items. Emit constant arrays outside main and copy their exact byte lengths.
(def (ir-place p n x) (place-item p n (int p)) x)
(def (ir-data p n d)
  (ir-id "@d" (int p)) (ir-id " = private constant [" (>> (align8 n) 3)) (ir-str " x i64] [")
  (rec go (i 0)
    (if (< i n)
      (do (if i (ir-byte ',')) (if (= (& i 127) 0) (ir-byte 10))
          (ir-str "i64 ") (ir-word (load8 (+ p d i) 0)) (go (+ i 8)))))
  (ir-str "]\n") d)
(def (ir-address p) (ir-str "ptr inttoptr (i64 ") (ir-word (int p)) (ir-str " to ptr)"))
(def (ir-install p n d)
  (ir-str "  call void @llvm.memcpy.p0.p0.i64(") (ir-address p)
  (ir-id ", ptr @d" (int p)) (ir-id ", i64 " n) (ir-str ", i1 false)\n") d)
(def (ir-entry n)
  (let (f (fn n))
    (ir-str "  store ptr ") (ir-fn n) (ir-str ", ") (ir-address (+ f CODE-WORD)) (ir-byte 10)
    (ir-str "  store i64 ") (ir-word (<< (fn-params f) 48)) (ir-str ", ") (ir-address (+ f 32)) (ir-byte 10)
    (ir-str "  store i32 ") (ir-word (fn-notes f)) (ir-str ", ") (ir-address (+ f 40)) (ir-byte 10)))
(room IR-ARCHIVE 8)
(def (ir-archive-set p) (store8 IR-ARCHIVE 0 p))
(def (ir-block n)
  (let (own (load8 IR-OUT 0) dir (if (load4 (nth own n) 4) own (if HOST-MAC (load8 IR-ARCHIVE 0) (load8 (fn 1) 32))) pos (nth dir n))
    (if (not (load4 pos 4)) (over-budget "missing LLVM function\n" n 0 0))
    (out (+ dir (load4 pos 0)) (load4 pos 4))))
(def (ir-flush start) (out (+ (load8 IR-OUT 0) start) (- (ir-size) start)))
(closed (ir-image path main gap start end)
  (ensure-fn-num ir-place)
  (ensure-fn-num ir-data)
  (ensure-fn-num ir-install)
  (ensure-fn-num text-bytes)
  (ensure-fn-num object-bytes)
  (let (memory (behind-table) d (- (own-clear (- end memory)) memory) head (own FN) from (ir-size))
    (if (< (open-output path) 0) (wrong "cannot write LLVM file\n"))
    (ir-str (if HOST-MAC IR-HEAD-DARWIN IR-HEAD-LINUX)) (ir-word (int (table))) (ir-str IR-ENTRY) (ir-num FN)
    (ir-str "\n  %f = add i64 %b, %off\n  %code = add i64 %f, ") (ir-num CODE-WORD)
    (ir-str "\n  %slot = inttoptr i64 %code to ptr\n  %fn = load ptr, ptr %slot\n  ret ptr %fn\n}\n")
    (ir-str IR-INTRINSICS) (ir-byte 10) (ir-str (if HOST-MAC LLVM-DARWIN LLVM-LINUX)) (ir-byte 10)
    (ir-flush from)
    (rec go (n FIRST-OWN) (if (< n (made)) (do (if (reached-block n) (ir-block n)) (go (+ n 1)))))
    (let (at (ir-size))
      (image-header head) (store8 head 8 (pages end)) (store8 head 56 start)
      (ir-data (table) FN (- head (table)))
      ;; A collector scan advances by header size, so retain the entire fixed interval.
      (rec keep (p start) (if (< p end) (do (ir-place p 0 0) (keep (+ p (object-bytes p))))))
      (each-item memory gap text-bytes ir-place 0)
      (each-item gap end object-bytes ir-place 0)
      (put-items gap gap end d)
      (each-item memory gap text-bytes ir-data d)
      (each-item gap end object-bytes ir-data d)
      (ir-str (if HOST-MAC IR-MAIN-HEAD-DARWIN IR-MAIN-HEAD-LINUX)) (ir-str IR-MAIN) (ir-word (int (+ (table) VALUES-AT))) (ir-str ", ptr @top\n")
      (ir-install (table) FN 0)
      (rec go (n FIRST-OWN) (if (< n (made)) (do (if (and (entry-needed n) (reached-block n)) (ir-entry n)) (go (+ n 1)))))
      (each-item memory gap text-bytes ir-install d)
      (each-item gap end object-bytes ir-install d)
      (ir-str "  %r = call i64 ") (ir-fn main) (ir-str "(i64 %stack, i64 0, i64 0, i64 0, i64 0, i64 0, i64 0, i64 0)\n  %rc = trunc i64 %r to i32\n  ret i32 %rc\n}\n")
      (ir-flush at))))
