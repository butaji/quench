// internalBinding('wasi') for lib/wasi.js: the calls themselves are qc/kernel/wasi.qc, the ones `quench app.wasm` makes.
const TAKES = { args_get: 2, args_sizes_get: 2, clock_res_get: 2, clock_time_get: 3, environ_get: 2, environ_sizes_get: 2, fd_advise: 4, fd_allocate: 3, fd_close: 1, fd_datasync: 1, fd_fdstat_get: 2,
  fd_fdstat_set_flags: 2, fd_fdstat_set_rights: 3, fd_filestat_get: 2, fd_filestat_set_size: 2, fd_filestat_set_times: 4, fd_pread: 5, fd_prestat_get: 2, fd_prestat_dir_name: 3, fd_pwrite: 5, fd_read: 4,
  fd_readdir: 5, fd_renumber: 2, fd_seek: 4, fd_sync: 1, fd_tell: 2, fd_write: 4, path_create_directory: 3, path_filestat_get: 5, path_filestat_set_times: 7, path_link: 7, path_open: 9, path_readlink: 6,
  path_remove_directory: 3, path_rename: 6, path_symlink: 5, path_unlink_file: 3, poll_oneoff: 4, proc_raise: 1, random_get: 2, sched_yield: 0, sock_accept: 3, sock_recv: 6, sock_send: 5, sock_shutdown: 2 };
const H = $262, EINVAL = 28;
const bufferOf = Object.getOwnPropertyDescriptor(WebAssembly.Memory.prototype, 'buffer').get;
const failed = (kind, code, message) => Object.assign(new kind(message), { code });
export default {
  wasi: (N) => ({
    WASI: function WASI(args, env, preopens, stdio) {
      const call = H.wasi(args, env, preopens, stdio), begun = call('', new Uint8Array(0));
      if (begun) throw failed(Error, 'UVWASI_ENOENT', 'uvwasi_init');
      let memory, buffer, bytes;
      const view = () => { if (memory.buffer !== buffer) bytes = new Uint8Array(buffer = memory.buffer); return bytes; };
      for (const name of Object.keys(TAKES)) this[name] = (...a) => {
        if (a.length !== TAKES[name]) return EINVAL;
        for (const v of a) if (typeof v !== 'number' && typeof v !== 'bigint') return EINVAL;
        if (!memory) throw failed(Error, 'ERR_WASI_NOT_STARTED', 'wasi.start() has not been called');
        return call(name, view(), ...a);
      };
      this.proc_exit = (code) => N.exit(code);
      this._setMemory = (m) => {
        try { bufferOf.call(m); } catch { throw failed(TypeError, 'ERR_INVALID_ARG_TYPE', '"instance.exports.memory" property must be a WebAssembly.Memory object'); }
        memory = m;
      };
    }
  }),
};
