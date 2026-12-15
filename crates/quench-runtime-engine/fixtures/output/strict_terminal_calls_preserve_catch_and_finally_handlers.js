// forms: Specialized

      'use strict';
      function bad() { throw 17; }
      function caught() { try { return bad(); } catch (error) { return error + 1; } }
      function nested() {
        try { return bad(); }
        catch (error) { try { return bad(); } catch (inner) { return inner + error; } }
      }
      const events = [];
      function finalized() {
        try { return bad(); }
        catch (error) { return error + 2; }
        finally { events.push('finally'); }
      }
      function nativeError() { try { return JSON.parse(']'); } catch (error) { return error.name; } }
      function protectedCall(fn) { try { return fn(); } catch (error) { return error + 3; } }
      print(JSON.stringify([caught(), nested(), finalized(), nativeError(), protectedCall(bad), events]));
    
// expect: [18,34,19,"SyntaxError",20,["finally"]]
