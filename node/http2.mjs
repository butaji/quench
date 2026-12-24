// HTTP/2 is the system's libnghttp2: here are its callbacks, and the session and stream handles that lib/internal/http2/core.js drives, after node_http2.cc.
import { natives } from './napi.mjs';
const SETTINGS = [1, 2, 4, 5, 3, 6, 8], CUSTOM = 8, FLAGS = 7, SENT = [0, 1, 4, 2, 3, 5, 6]; // settingsBuffer[i] is the setting SETTINGS[i]; SENT is the order they go out in; the count of custom ones, then [id, value]...
const OPTIONS = ['max_deflate_dynamic_table_size', 'max_reserved_remote_streams', 'max_send_header_block_length', 'peer_max_concurrent_streams', , , , , , 'max_settings', , , 'no_rfc9113_leading_and_trailing_ws_validation'];
const build = (N) => {
  const { C, K } = N, H2 = K.http2, L = N.library(['libnghttp2.so.14'], 'node:http2 needs nghttp2'), STREAM = 512, CHUNK = 128;
  const bits = N.K.pick(['kSessionHasRemoteSettingsListeners', 'kSessionRemoteSettingsIsUpToDate', 'kSessionHasPingListeners', 'kSessionHasAltsvcListeners']), settingsBuffer = new Uint32Array(29), optionsBuffer = new Uint32Array(14), sessionState = new Float64Array(9), streamState = new Float64Array(6);
  const { Buffer } = N.require('buffer'), words = (p, n) => new Uint32Array(N.mem(p, n).buffer), whole = (b, i) => b[i + 1] * 2 ** 32 + b[i], latin = (p, n) => N.text(N.mem(p, n), 4);
  const out = new Uint32Array(2), ref = (f) => { f(out); return whole(out, 0); }, gone = new FinalizationRegistry((h) => L.nghttp2_session_del(h));
  // The JavaScript functions core.js gives; NOW is the session nghttp2 is at work for; TOP is whether the event loop entered it, and so ticks run after each callback.
  for (const [k, value] of Object.entries(K.http2Hidden)) Object.defineProperty(H2, k, { __proto__: null, value });
  let on = {}, now, top = false, table;
  const say = (self, f, ...a) => { if (typeof f !== 'function') return; const was = top, frame = N.boot.frame; top = false; N.boot.frame = self.frame ?? frame; try { if (was) return N.enter(() => f.apply(self, a)); return f.apply(self, a); } catch (e) { N.fatal(e, false); } finally { top = was; N.boot.frame = frame; } };
  const run = (s, f) => { const was = now; now = s; try { return f(); } finally { now = was; } };
  const A = new Uint32Array(32), int = (i) => A[2 * i] | 0, at = (i) => whole(A, 2 * i), F = new Uint32Array(16);
  /** The frame at P: what the callbacks need of it. */
  const frame = (p) => { N.c('memcpy', F, p, 64); const type = F[3] & 255; return { length: F[0], type, flags: F[3] >> 8 & 255, stream: F[2] | 0, id: type === C.NGHTTP2_PUSH_PROMISE ? F[10] | 0 : F[2] | 0, body: F.slice(4) }; };
  const TOO_MANY = 'ERR_HTTP2_TOO_MANY_INVALID_FRAMES', wrong = (s, code) => say(s, on.error, code);
  const RECEIVED = {
    [C.NGHTTP2_DATA]: (s, f, st) => { if (st && !st.dead && f.flags & 1) say(st, st.give, C.UV__EOF); else if (f.length === 0 && s.invalid++ > s.limits[1]) { s.why = TOO_MANY; return 1; } },
    [C.NGHTTP2_HEADERS]: (s, f, st) => { if (!st || st.dead) return; const { headers, secret } = st; s.used -= st.size; st.size = 0; st.headers = []; st.secret = []; say(s, on.headers, st, f.id, st.category, f.flags, headers, secret); },
    [C.NGHTTP2_SETTINGS]: (s, f) => {
      if (f.flags & 1) { const cb = s.settled.shift(); if (cb) cb(true); else wrong(s, C.NGHTTP2_ERR_PROTO); return; }
      s.fields[0] &= ~(1 << bits.kSessionRemoteSettingsIsUpToDate); const list = words(whole(f.body, 2), 8 * f.body[0]);
      for (let i = 0; i < list.length; i += 2) if (s.theirs.has(list[i])) s.theirs.set(list[i], list[i + 1]);
      if (s.fields[0] & 1 << bits.kSessionHasRemoteSettingsListeners) say(s, on.settings);
    },
    [C.NGHTTP2_PRIORITY]: (s, f) => { if (s.fields[1]) say(s, on.priority, f.id, f.body[0] | 0, f.body[1] | 0, !!(f.body[2] & 255)); },
    [C.NGHTTP2_GOAWAY]: (s, f) => { const n = f.body[4]; say(s, on.goaway, f.body[1], f.body[0] | 0, n ? Buffer.from(N.mem(whole(f.body, 2), n)) : undefined); },
    [C.NGHTTP2_PING]: (s, f) => {
      const data = Buffer.from(new Uint8Array(f.body.buffer).slice(0, 8));
      if (f.flags & 1) { const cb = s.pings.shift(); if (cb) cb(true, data); else wrong(s, C.NGHTTP2_ERR_PROTO); } else if (s.fields[0] & 1 << bits.kSessionHasPingListeners) say(s, on.ping, data);
    },
    [C.NGHTTP2_ALTSVC]: (s, f) => { if (!(s.fields[0] & 1 << bits.kSessionHasAltsvcListeners)) return; const a = words(whole(f.body, 0), 32); say(s, on.altsvc, f.id, latin(whole(a, 0), a[2]), latin(whole(a, 4), a[6])); },
    [C.NGHTTP2_ORIGIN]: (s, f) => { const o = words(whole(f.body, 0), 16), all = words(whole(o, 2), 16 * o[0]); say(s, on.origin, Array.from({ length: o[0] }, (_, i) => latin(whole(all, 4 * i), all[4 * i + 2]))); },
  };
  RECEIVED[C.NGHTTP2_PUSH_PROMISE] = RECEIVED[C.NGHTTP2_HEADERS];
  const CODES = { [C.NGHTTP2_ERR_STREAM_CLOSED]: C.NGHTTP2_STREAM_CLOSED, [C.NGHTTP2_ERR_HEADER_COMP]: C.NGHTTP2_COMPRESSION_ERROR, [C.NGHTTP2_ERR_FRAME_SIZE_ERROR]: C.NGHTTP2_FRAME_SIZE_ERROR, [C.NGHTTP2_ERR_FLOW_CONTROL]: C.NGHTTP2_FLOW_CONTROL_ERROR, [C.NGHTTP2_ERR_REFUSED_STREAM]: C.NGHTTP2_REFUSED_STREAM, [C.NGHTTP2_ERR_PROTO]: C.NGHTTP2_PROTOCOL_ERROR, [C.NGHTTP2_ERR_HTTP_HEADER]: C.NGHTTP2_PROTOCOL_ERROR, [C.NGHTTP2_ERR_HTTP_MESSAGING]: C.NGHTTP2_PROTOCOL_ERROR };
  // What nghttp2 calls. Each reads its arguments before it does anything else: another call may come in between.
  const CALLBACKS = {
    on_begin_frame_callback: () => { if (now.under && now.under.fd !== -1) return 0; now.aborted = true; return C.NGHTTP2_ERR_CALLBACK_FAILURE; },
    on_begin_headers_callback: () => {
      const s = now, { id, body } = frame(at(2)), category = body[10], st = s.streams.get(id);
      if (st) { if (!st.dead) { s.used -= st.size; Object.assign(st, { size: 0, headers: [], secret: [], category }); } return 0; }
      if (s.streams.size < (L.nghttp2_session_get_local_settings(s.h, C.NGHTTP2_SETTINGS_MAX_CONCURRENT_STREAMS) >>> 0) && s.used + STREAM <= s.room) { new Http2Stream(s, id, category, 0); s.rejected = 0; return 0; }
      if (s.rejected++ > s.limits[2]) return C.NGHTTP2_ERR_CALLBACK_FAILURE;
      L.nghttp2_submit_rst_stream(s.h, 0, id, C.NGHTTP2_ENHANCE_YOUR_CALM); return C.NGHTTP2_ERR_TEMPORAL_CALLBACK_FAILURE;
    },
    on_header_callback: () => {
      const s = now, p = at(3), n = at(4), q = at(5), m = at(6), flags = int(7), st = s.streams.get(frame(at(2)).id); if (!st) return C.NGHTTP2_ERR_TEMPORAL_CALLBACK_FAILURE;
      if (st.dead || !n) return 0; const size = n + m + 32;
      if (s.used + size > s.room || st.headers.length === 2 * s.pairs || st.size + size > st.most) { st.rstStream(C.NGHTTP2_ENHANCE_YOUR_CALM); return C.NGHTTP2_ERR_TEMPORAL_CALLBACK_FAILURE; }
      const name = latin(p, n); st.headers.push(name, latin(q, m)); if (flags & C.NGHTTP2_NV_FLAG_NO_INDEX) st.secret.push(name); st.size += size; s.used += size; return 0;
    },
    on_frame_recv_callback: () => { const s = now, f = frame(at(2)); return RECEIVED[f.type]?.(s, f, s.streams.get(f.id)) | 0; },
    on_stream_close_callback: () => { const code = A[6], st = now.streams.get(int(2)); if (!st || st.dead) return 0; st.closed = true; st.code = code; if (say(st, on.close, code) === false) st.destroy(); return 0; },
    on_data_chunk_recv_callback: () => {
      const s = now, st = s.streams.get(int(3)), p = at(4), n = at(5); if (!n) return 0; L.nghttp2_session_consume_connection(s.h, n); if (!st || st.dead) return 0;
      st.unread += n; st.chunks.push(n); st.held += n + CHUNK; s.queued += n + CHUNK; s.used += n + CHUNK; st.bytesRead += n;
      const state = N.streamState; state[0] = n; state[1] = p - s.base; say(st, st.onread, s.bytes.buffer); if (st.dead) return 0;
      if (st.reading) L.nghttp2_session_consume_stream(s.h, st.num, n); else st.paused += n; if (st.waiting > 4096) s.send(); return 0;
    },
    on_frame_not_send_callback: () => {
      const s = now, code = int(3), f = frame(at(2)); if ([C.NGHTTP2_ERR_SESSION_CLOSING, C.NGHTTP2_ERR_STREAM_CLOSED, C.NGHTTP2_ERR_STREAM_CLOSING].includes(code) && f.type !== C.NGHTTP2_GOAWAY) return 0;
      say(s, on.frameError, f.stream, f.type, CODES[code] ?? C.NGHTTP2_INTERNAL_ERROR); return 0;
    },
    on_invalid_header_callback: () => 0, // leaves the header out; without this the stream would end
    error_callback2: () => { if (int(2) === C.NGHTTP2_ERR_SETTINGS_EXPECTED) wrong(now, C.NGHTTP2_ERR_PROTO); return 0; },
    on_invalid_frame_recv_callback: () => {
      const s = now, code = int(3); if (s.invalid++ > s.limits[1]) { s.why = TOO_MANY; return 1; }
      if (code < C.NGHTTP2_ERR_FATAL || [C.NGHTTP2_ERR_STREAM_CLOSED, C.NGHTTP2_ERR_FLOW_CONTROL, C.NGHTTP2_ERR_PROTO].includes(code)) wrong(s, code); return 0;
    },
    on_frame_send_callback: () => { const s = now; if (frame(at(2)).type === C.NGHTTP2_GOAWAY) if (s.goaways > 0) s.goaways--; else if (!s.closing && !s.dead) s.gone = true; return 0; },
    select_padding_callback: () => { const most = at(3), n = frame(at(2)).length; return now.padding === H2.PADDING_STRATEGY_MAX ? most : now.padding === H2.PADDING_STRATEGY_ALIGNED && (n + 9) % 8 ? Math.min(most, n + 8 - (n + 9) % 8) : n; },
    /** Copies what the stream has to send to the frame being made. */
    data: () => {
      const s = now, st = s.streams.get(int(2)), to = at(3), room = at(4), flags = at(5); if (!st) return C.NGHTTP2_ERR_TEMPORAL_CALLBACK_FAILURE; let n = 0;
      while (st.queue.length && n < room) { const it = st.queue[0], k = Math.min(it.b.length - it.o, room - n); if (k) N.c('memcpy', to + n, it.o ? it.b.subarray(it.o) : it.b, k); n += k; it.o += k; if (it.o === it.b.length) { s.written.push(it.req); st.queue.shift(); } }
      st.waiting -= n; s.used -= n; if (st.queue.length) return n; if (!st.ended) return n || C.NGHTTP2_ERR_DEFERRED;
      const more = st.trailing; N.c('memcpy', flags, Uint32Array.of(C.NGHTTP2_DATA_FLAG_EOF | (more ? C.NGHTTP2_DATA_FLAG_NO_END_STREAM : 0)), 4); if (more) { st.trailing = false; say(st, on.trailers); } return n;
    },
  };
  /** The callbacks as nghttp2 takes them, without and with the choice of padding, and the source of DATA frames. */
  const calls = () => {
    if (table) return table; const lib = natives(N, A, CALLBACKS), f = (n) => N.c('dlsym', lib, n);
    const set = (...skip) => { const p = ref((q) => L.nghttp2_session_callbacks_new(q)); for (const n of Object.keys(CALLBACKS)) if (n !== 'data' && !skip.includes(n)) L[`nghttp2_session_callbacks_set_${n}`](p, f(n)); return p; };
    return table = { plain: set('select_padding_callback'), padded: set(), source: [0, f('data')] };
  };
  /** nghttp2_nv for each header in LIST, core.js's [names, values and flags with zeros between, count]: [their address or 0, how many]. */
  const fields = ([text, count]) => {
    if (!count) return [0, 0]; const b = N.bytes(text, 4), base = N.addr(b), all = []; let n = 0;
    for (let p = 0; p < b.length; n++) { const q = b.indexOf(0, p), r = b.indexOf(0, q + 1); if (n === count) return fields(['\0\0\0', 1]); all.push(base + p, base + q + 1, q - p, r - q - 1, b[r + 1]); p = r + 2; }
    kept = b; return [all, n];
  }; let kept; // nghttp2 still reads the last buffer: a name holds it
  const priority = (parent, weight, exclusive) => Int32Array.of(parent | 0, weight | 0, exclusive === true ? 1 : 0), source = (options) => options & 1 ? 0 : calls().source;
  /** The settings in settingsBuffer: [id, value]... */
  const entries = () => {
    const b = settingsBuffer, list = SENT.filter((i) => b[FLAGS] & 1 << i).flatMap((i) => [SETTINGS[i], b[i]]);
    return Uint32Array.from([...list, ...b.subarray(CUSTOM + 1, CUSTOM + 1 + 2 * b[CUSTOM])]);
  };
  class Http2Session {
    frame = N.boot.frame; fields = new Uint8Array(12); limits = new Uint32Array(this.fields.buffer); streams = new Map(); pings = []; settled = []; written = []; resets = new Set(); ours = new Map(); theirs = new Map(); chunksSentSinceLastWrite = 0;
    next = new Uint32Array(2); used = 0; queued = 0; invalid = 0; rejected = 0; goaways = 0; sent = 0; under = null; closing = false; dead = false;
    constructor(type) {
      const o = optionsBuffer, has = (i) => o[13] >> i & 1, option = ref((p) => L.nghttp2_option_new(p)), { plain, padded } = calls(); this.limits[1] = 1000; this.limits[2] = 100;
      L.nghttp2_option_set_no_closed_streams(option, 1); L.nghttp2_option_set_no_auto_window_update(option, 1); L.nghttp2_option_set_peer_max_concurrent_streams(option, 100);
      if (type === H2.NGHTTP2_SESSION_CLIENT) for (const t of [C.NGHTTP2_ALTSVC, C.NGHTTP2_ORIGIN]) L.nghttp2_option_set_builtin_recv_extension_type(option, t);
      OPTIONS.forEach((n, i) => { if (has(i)) L[`nghttp2_option_set_${n}`](option, o[i]); }); if (has(10) && has(11)) L.nghttp2_option_set_stream_reset_rate_limit(option, o[11], o[10]);
      this.padding = has(4) ? o[4] : 0; this.pairs = Math.max(has(5) ? o[5] : 128, type === H2.NGHTTP2_SESSION_CLIENT ? 1 : 4); this.mostPings = has(6) ? o[6] : 10; this.mostSettings = has(7) ? o[7] : 10; this.room = has(8) ? o[8] * 1e6 : 1e7;
      for (let i = 0; i < settingsBuffer[CUSTOM]; i++) this.theirs.set(settingsBuffer[CUSTOM + 1 + 2 * i] & 0xffff, undefined);
      this.h = ref((p) => L[type === H2.NGHTTP2_SESSION_CLIENT ? 'nghttp2_session_client_new2' : 'nghttp2_session_server_new2'](p, this.padding ? padded : plain, 0, option)); L.nghttp2_option_del(option); gone.register(this, this.h);
    }
    getAsyncId() { return this.aid ??= N.nextId(); }
    /** F, and then what it left to be sent goes out in the next turn. */
    within(f) { if (this.busy || this.scheduled) return f(); this.busy = true; try { return f(); } finally { this.busy = false; this.schedule(); } }
    schedule() { if (this.scheduled || !L.nghttp2_session_want_write(this.h)) return; this.scheduled = true; N.later(() => { if (this.scheduled) this.send(); }); }
    consume(handle) { this.under = handle; handle.tap = (n, b) => { const was = top; top = handle.fd !== undefined; try { this.got(n, b); } finally { top = was; } }; }
    receive(b) { this.got(b.byteLength, N.u8(b)); }
    got(n, b) {
      const u = this.under; if (n < 0) { const tap = u.tap; u.tap = undefined; say(u, u.give, n); u.tap ??= this.under && tap; return; } if (!n || this.aborted) return;
      this.within(() => {
        this.bytes = b.slice(0, n); this.base = N.addr(this.bytes); this.why = null; this.receiving = true; this.used += n; const r = run(this, () => L.nghttp2_session_mem_recv(this.h, this.bytes, n)); this.receiving = false; this.used -= n; this.bytes = null;
        if (this.pending && !this.dead) { const [code, closed] = this.pending; this.pending = null; this.finish(code, closed); } if (this.aborted) return;
        if (r >= 0 && !this.dead) this.send(); if (r < 0) say(this, on.error, r, this.why);
      }); this.pause();
    }
    flushing() { return this.graceful && !L.nghttp2_session_want_read(this.h) && !!(L.nghttp2_session_want_write(this.h) || this.writing); }
    pause() { if (this.under && !this.stopped && !this.closing && (this.flushing() || this.queued >= this.room)) { this.stopped = true; this.under.readStop(); } }
    resume() { if (this.under && this.stopped && !this.closing && !this.dead && !this.flushing() && !this.writing && this.queued < this.room) { this.stopped = false; this.under.readStart(); } }
    /** Sends what nghttp2 has; 1 if that is already going on. */
    send() {
      if (this.dead) return 0; this.scheduled = false; if (this.sending) return 1; this.sending = true; const parts = []; for (let n; (n = run(this, () => L.nghttp2_session_mem_send(this.h, this.next))) > 0;) parts.push(N.mem(whole(this.next, 0), n));
      if (!this.under || !parts.length) { this.clear(); this.graceNote(); return 0; } this.sent++; this.writing = true;
      const r = this.under.writeBytes({ oncomplete: () => { this.graceNote(); this.writing = false; this.clear(); this.resume(); if (this.dead) this.done(); else this.schedule(); } }, N.join(parts)); if (r < 0 || !N.streamState[3]) { this.writing = false; this.clear(); this.graceNote(); }
      this.pause(); if (this.gone || !this.hasPendingData() && [...this.streams.values()].some((s) => !s.closed && !s.dead)) { this.gone = false; if (!this.closing && !this.dead) wrong(this, C.NGHTTP2_ERR_PROTO); } return 0;
    }
    clear() { this.sending = false; for (const req of this.written.splice(0)) say(req, req.oncomplete, 0); if (this.resets.size) { const ids = [...this.resets]; this.resets.clear(); this.send(); for (const id of ids) this.streams.get(id)?.reset(); } }
    graceNote() { if (this.graceful && !this.gone && !this.hasPendingData()) say(this, this.ongracefulclosecomplete); }
    done() { say(this, this.ondone); if (this.under) { this.stopped = false; this.under.readStart(); } }
    destroy(code, closed) { if (this.closing) return; this.closing = true; if (this.receiving) this.pending = [code, closed === true]; else this.finish(code, closed === true); }
    finish(code, closed) {
      if (this.under) { this.stopped = true; this.under.readStop(); } if (!closed) { L.nghttp2_session_terminate_session(this.h, code >>> 0); this.send(); } else if (this.under) { this.under.tap = undefined; this.under = null; }
      this.dead = true; if (!this.writing || !this.under) this.done(); for (const cb of this.pings.splice(0)) N.later(() => cb(false));
    }
    request(list, options, ...p) { return this.within(() => { const id = L.nghttp2_submit_request(this.h, priority(...p), ...fields(list), source(options), 0); return id > 0 ? new Http2Stream(this, id, C.NGHTTP2_HCAT_HEADERS, options) : id; }); }
    #ask(list, most, cb, send) { const t = N.now(), done = (ok, data) => say(this, cb, ok, N.now() - t, data); if (list.length >= most) { done(false); return false; } this.within(send); list.push(done); return true; }
    ping(data, cb) { return this.#ask(this.pings, this.mostPings, cb, () => L.nghttp2_submit_ping(this.h, 0, data ? N.u8(data) : N.enc('quench h'))); }
    settings(cb) { const e = entries(); return this.#ask(this.settled, this.mostSettings, cb, () => { for (let i = 0; i < e.length; i += 2) if (e[i] >= FLAGS && e[i] !== 8) this.ours.set(e[i], e[i + 1]); L.nghttp2_submit_settings(this.h, 0, e, e.length / 2); }); }
    goaway(code, last, data) { if (this.dead) return; this.within(() => { const n = () => L.nghttp2_session_get_outbound_queue_size(this.h), was = n(), b = data && N.u8(data); if (!L.nghttp2_submit_goaway(this.h, 0, last > 0 ? last : L.nghttp2_session_get_last_proc_stream_id(this.h), code, b?.length ? b : 0, b?.length ?? 0) && n() > was) this.goaways++; }); }
    altsvc(id, origin, value) { this.within(() => { const o = N.bytes(origin, 4), v = N.bytes(value, 4); L.nghttp2_submit_altsvc(this.h, 0, id, o.length ? o : 0, o.length, v, v.length); }); }
    origin(text, count) { this.within(() => { const b = N.bytes(text, 4), base = N.addr(b); let p = 0; L.nghttp2_submit_origin(this.h, 0, count ? text.split('\0').slice(0, count).flatMap((o) => { const e = [base + p, o.length]; p += o.length + 1; return e; }) : 0, count); }); }
    setNextStreamID(id) { return L.nghttp2_session_set_next_stream_id(this.h, id) >= 0; } setLocalWindowSize(n) { return L.nghttp2_session_set_local_window_size(this.h, 0, 0, n); }
    updateChunksSent() { return this.chunksSentSinceLastWrite = this.sent; } hasPendingData() { return !!(L.nghttp2_session_want_write(this.h) || L.nghttp2_session_want_read(this.h)); } setGracefulClose() { this.graceful = true; }
    refreshState() { ['effective_local_window_size', 'effective_recv_data_length', 'next_stream_id', 'local_window_size', 'last_proc_stream_id', 'remote_window_size', 'outbound_queue_size', 'hd_deflate_dynamic_table_size', 'hd_inflate_dynamic_table_size'].forEach((n, i) => { sessionState[i] = L['nghttp2_session_get_' + n](this.h); }); }
    #settings(get, custom) { SETTINGS.forEach((id, i) => { settingsBuffer[i] = L[get](this.h, id); }); const list = [...custom].filter(([, v]) => v !== undefined); settingsBuffer[CUSTOM] = list.length; settingsBuffer.set(list.flat(), CUSTOM + 1); }
    localSettings() { this.#settings('nghttp2_session_get_local_settings', this.ours); } remoteSettings() { this.#settings('nghttp2_session_get_remote_settings', this.theirs); }
  }
  class Http2Stream extends N.StreamBase {
    frame = N.boot.frame; queue = []; waiting = 0; headers = []; secret = []; size = 0; chunks = []; unread = 0; held = 0; paused = 0; reading = false; ended = false; closed = false; dead = false; code = 0;
    constructor(session, id, category, options) { super(); Object.assign(this, { session, num: id, category, trailing: !!(options & 2), most: Math.min(L.nghttp2_session_get_local_settings(session.h, C.NGHTTP2_SETTINGS_MAX_HEADER_LIST_SIZE) >>> 0, 16777215) }); session.streams.set(id, this); session.used += STREAM; if (options & 1) this.shutdown(); }
    id() { return this.num; } getAsyncId() { return this.aid ??= N.nextId(); }
    #in(f) { return this.session.within(() => f(this.session.h, this.num)); }
    writeBytes(req, b) { const s = N.streamState; s[2] = b.length; s[3] = 1; if (this.ended || this.dead) return C.UV__EOF; this.#in((h, id) => { this.queue.push({ req, b, o: 0 }); this.waiting += b.length; this.session.used += b.length; L.nghttp2_session_resume_data(h, id); }); s[2] = b.length; s[3] = 1; return 0; }
    shutdown() { if (this.dead) return -C.EPIPE; this.#in((h, id) => { this.ended = true; L.nghttp2_session_resume_data(h, id); }); return 1; }
    readStart() { this.#in((h, id) => { this.reading = true; L.nghttp2_session_consume_stream(h, id, this.paused); this.paused = 0; this.session.resume(); }); return 0; } readStop() { this.reading = false; return 0; }
    consumeInbound(left) {
      const s = this.session; if (this.dead || !(left < this.unread)) return; let n = this.unread - left, freed = n; this.unread = left;
      while (n > 0) { if (n < this.chunks[0]) { this.chunks[0] -= n; break; } n -= this.chunks.shift(); freed += CHUNK; } this.held -= freed; s.queued -= freed; s.used -= freed; s.resume();
    }
    respond(list, options) { return this.#in((h, id) => { if (options & 2) this.trailing = true; return L.nghttp2_submit_response(h, id, ...fields(list), this.ended ? 0 : source(options)); }); }
    info(list) { return this.#in((h, id) => L.nghttp2_submit_headers(h, 0, id, 0, ...fields(list), 0)); }
    trailers(list) { return this.#in((h, id) => list[1] ? L.nghttp2_submit_trailer(h, id, ...fields(list)) : L.nghttp2_submit_data(h, 1, id, source(0))); }
    pushPromise(list, options) { return this.#in((h, id) => { const n = L.nghttp2_submit_push_promise(h, 0, id, ...fields(list), 0); return n > 0 ? new Http2Stream(this.session, n, C.NGHTTP2_HCAT_HEADERS, options) : n; }); }
    priority(parent, weight, exclusive, silent) { this.#in((h, id) => { const p = priority(parent, weight, exclusive); if (silent === true) L.nghttp2_session_change_stream_priority(h, id, p); else L.nghttp2_submit_priority(h, 0, id, p); }); }
    rstStream(code) {
      const s = this.session, cancel = code === C.NGHTTP2_CANCEL; this.code = code;
      if (s.receiving && !this.waiting ? cancel : s.busy && cancel || !(s.busy && code === C.NGHTTP2_REFUSED_STREAM) && s.send()) s.resets.add(this.num); else this.reset();
    }
    reset() { this.session.resets.delete(this.num); this.#in((h, id) => L.nghttp2_submit_rst_stream(h, 0, id, this.code)); }
    destroy() { if (this.dead) return; this.dead = true; if (this.session.receiving) N.later(() => this.#end()); else this.#end(); }
    #end() {
      const s = this.session; if (s.resets.has(this.num)) this.reset(); if (!s.streams.delete(this.num)) return; s.used -= STREAM + this.size + this.held + this.waiting; s.queued -= this.held; s.resume();
      N.later(() => { for (const { req } of this.queue.splice(0)) say(req, req.oncomplete, -C.ECANCELED); });
    }
    refreshState() { const { h } = this.session, p = L.nghttp2_session_find_stream(h, this.num); streamState.set(p ? [...['state', 'weight', 'sum_dependency_weight'].map((n) => L['nghttp2_stream_get_' + n](p)), ...['local_close', 'remote_close', 'local_window_size'].map((n) => L['nghttp2_session_get_stream_' + n](h, this.num))] : [C.NGHTTP2_STREAM_STATE_IDLE, 0, 0, 0, 0, 0]); }
  }
  return { constants: H2, nameForErrorCode: K.http2Errors, kBitfield: 0, kSessionPriorityListenerCount: 1, kSessionFrameErrorListenerCount: 2, kSessionMaxInvalidFrames: 4, kSessionMaxRejectedStreams: 8, kSessionUint8FieldCount: 12, ...bits, sessionState, streamState, streamStats: new Float64Array(6), sessionStats: new Float64Array(9), settingsBuffer, optionsBuffer, Http2Session, Http2Stream,
    nghttp2ErrorString: (code) => N.cstr(L.nghttp2_strerror(code)), refreshDefaultSettings() { settingsBuffer.set([4096, 1, 65535, 16384, 0xffffffff, 65535, 0, 127, 0]); },
    packSettings() { const e = entries(), b = Buffer.alloc(e.length * 3); return L.nghttp2_pack_settings_payload(b, b.length, e, e.length / 2) < 0 ? undefined : b; },
    setCallbackFunctions(...f) { ['error', 'priority', 'settings', 'ping', 'headers', 'frameError', 'goaway', 'altsvc', 'origin', 'trailers', 'close'].forEach((n, i) => { on[n] = f[i]; }); } };
};
export default {
  http2: build,
  /** A file's bytes go to a stream; source.onread learns of the end or the error, then onunpipe runs. */
  stream_pipe: (N) => ({ StreamPipe: class StreamPipe {
    constructor(source, sink) { this.source = source; this.sink = sink; }
    start() {
      const { source: f, sink } = this, b = new Uint8Array(f.length < 0 ? 65536 : Math.min(f.length, 65536)), n = b.length ? f.offset < 0 ? N.sys('read', f.fd, b, b.length) : N.sys('pread64', f.fd, b, b.length, f.offset) : 0, end = (n) => { N.streamState[0] = n; f.onread(); this.unpipe(); };
      if (n <= 0) { if (!n) sink.shutdown({ oncomplete() {} }); end(n || N.C.UV__EOF); return; }
      if (f.offset >= 0) f.offset += n; if (f.length > 0) f.length -= n; const r = sink.writeBytes({ oncomplete: (e) => { if (this.over) return; if (e < 0) this.unpipe(); else this.start(); } }, b.subarray(0, n)); if (r < 0) this.unpipe();
    }
    unpipe() { if (this.over) return; this.over = true; N.later(() => this.onunpipe?.()); } isClosed() { return !!this.over; } pendingWrites() { return 0; }
  } }),
};
