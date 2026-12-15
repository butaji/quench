function bad() { throw Error('marker'); }
export function caught() { try { return bad(); } catch (error) { return error.message; } }
export function viaParameter(fn) { try { return fn(); } catch (error) { return error.message; } }
export function nested() { try { return bad(); } catch { try { return bad(); } catch { return null; } } }
export function finalized(events) { try { return bad(); } catch { return 42; } finally { events.push('finally'); } }
export { bad };
