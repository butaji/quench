export class EventEmitter {
  on(name: string | symbol, run: (...given: unknown[]) => void): this { return this; }
  once(name: string | symbol, run: (...given: unknown[]) => void): this { return this; }
  off(name: string | symbol, run: (...given: unknown[]) => void): this { return this; }
  addListener(name: string | symbol, run: (...given: unknown[]) => void): this { return this; }
  removeListener(name: string | symbol, run: (...given: unknown[]) => void): this { return this; }
  removeAllListeners(name?: string | symbol): this { return this; }
  emit(name: string | symbol, ...given: unknown[]): boolean { return true; }
  listenerCount(name: string | symbol): number { return 0; }
  setMaxListeners(count: number): this { return this; }
}
export { EventEmitter as default };
