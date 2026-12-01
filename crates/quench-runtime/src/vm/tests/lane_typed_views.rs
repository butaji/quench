//! VM regressions: lane typed views.

use super::*;

#[test]
fn lane_typed_view_cache_follows_detach_resize_sharing_and_slot_reuse() {
    // Typed element records read through a view's cached element address
    // (`TypedViewCache`); a transfer, a resize, another view of the buffer, a copy and new
    // views in reused slots each end the entry, so every read is the general read's.
    let source = r#"
function rd(a,k){return a[k];} function wr(a,k,v){a[k]=v;}
var h=0; function mix(v){ h = (h*31 + (v|0)) >>> 0; }
for (var r=0;r<200;r++){
  var a=new Float64Array(4); for(var i=0;i<4;i++) wr(a,i,i+0.5); var t=a.buffer.transfer(); mix(rd(a,0)===undefined); wr(a,0,9); mix(new Float64Array(t)[0]*2);
  var g=new ArrayBuffer(16,{maxByteLength:64}); var f=new Int32Array(g,0,4); for(var i=0;i<4;i++) wr(f,i,i*7); g.resize(8); mix(rd(f,1)===undefined); wr(f,1,5); g.resize(32); mix(rd(f,1)); mix(rd(f,3));
  var b=new ArrayBuffer(16); var u8=new Uint8Array(b), u32=new Uint32Array(b); for(var i=0;i<4;i++) wr(u32,i,0x01020304*(i+1)); mix(rd(u8,5)); wr(u8,0,255); mix(rd(u32,0));
  var s=u8.slice(0,4); wr(s,0,1); mix(rd(u8,0));
  var x=(r&1)? new Uint8Array(8): new Float32Array(8); wr(x,r&7,r+0.25); mix(rd(x,r&7)*4);
  var p=new Int16Array([1,2,3,4,5,6]); rd(p,0); p.copyWithin(0,3); mix(rd(p,0));
}
globalThis.answer = h;
    "#;
    let program = Engine::specialize(source, "lane-typed-view-cache.js").unwrap();
    let mut answers = Vec::new();
    for mode in [
        crate::ExecutionMode::Interpreted,
        crate::ExecutionMode::Compiled,
    ] {
        let mut vm = Vm::new(TestHost::default());
        vm.programs.enable_js_lane_methods();
        vm.set_execution_mode(mode);
        vm.execute(&program).unwrap();
        let global = vm.realm.globals;
        let atom = vm.intern_atom("answer");
        answers.push(vm.own_property(global, atom).and_then(Value::as_number));
    }
    // Node's answer for the same program.
    assert_eq!(answers, [Some(1069654188.0); 2]);
}

#[test]
fn lane_typed_address_reads_match_the_records_they_fuse() {
    // `heap[(p + K) >> S]` and `heap[p + K]` run as one record (`lane_typed_address_get`);
    // plain arrays, sums past int32, non-int bases, a reassigned global and a detached
    // buffer take the records' own path, so the results are the unfused program's.
    let source = r#"
var b=new ArrayBuffer(1<<16), h16=new Uint16Array(b), h32=new Int32Array(b), hf=new Float32Array(b), plain=[];
for (var i=0;i<1000;i++){ h32[i]=i*2654435761|0; plain.push(i*3); }
function f(p, q){ var s=0; for (var k=0;k<500;k++){ s += h16[(p+k)>>1]; s += h32[(p+4)>>2]; s += hf[(q+8)>>2]; s += h32[p+k]; s+= plain[(k+3)>>1]; } return s; }
var o=[]; for (var r=0;r<20;r++){ o.push(f(r*4, r*8)); }
o.push(f(-8, 0), f(2147483640, 4), f(0.5, 1), f(0x7ffffff0, 0x7ffffff0));
var t=h32; h32=plain; o.push(f(4,4)); h32=t; var b2=h32.buffer.transfer(); o.push(f(4,4));
var str=o.join(","), hh=0; for (var c=0;c<str.length;c++) hh=(hh*31+str.charCodeAt(c))>>>0; globalThis.answer = hh;
    "#;
    let program = Engine::specialize(source, "lane-typed-address.js").unwrap();
    let mut answers = Vec::new();
    for mode in [
        crate::ExecutionMode::Interpreted,
        crate::ExecutionMode::Compiled,
    ] {
        let mut vm = Vm::new(TestHost::default());
        vm.programs.enable_js_lane_methods();
        vm.set_execution_mode(mode);
        vm.execute(&program).unwrap();
        let global = vm.realm.globals;
        let atom = vm.intern_atom("answer");
        answers.push(vm.own_property(global, atom).and_then(Value::as_number));
    }
    // Node's answer for the same program.
    assert_eq!(answers, [Some(3967282668.0); 2]);
}

#[test]
fn lane_typed_address_stores_match_the_records_they_fuse() {
    // `heap[(p + K) >> S] = v` and `heap[p + K] = v` as one record
    // (`lane_typed_address_set`); every case it leaves runs the records' own path.
    let source = r#"
var b=new ArrayBuffer(1<<16), h16=new Int16Array(b), h32=new Int32Array(b), hf=new Float32Array(b), plain=[];
for (var i=0;i<1000;i++) plain.push(0);
function g(p, q, v){ for (var k=0;k<300;k++){ h16[(p+k)>>1] = v+k; h32[(p+4)>>2] = v*3; hf[(q+8)>>2] = v/7; h32[p+k] = k-v; plain[(k+3)>>1] = v; } }
var o=[]; for (var r=0;r<20;r++){ g(r*4, r*8, r*1000+0.5); o.push(h16[r], h32[r+3], hf[r+5], plain[r]); }
g(-8, 0, 1); g(2147483640, 4, 2); g(0.5, 1, 3); g(0x7ffffff0, 0x7ffffff0, 4); o.push(h32[0], h32[2], hf[3]);
var t=h32; h32=plain; g(4,4,5); o.push(plain[1], plain[4]); h32=t; var b2=h32.buffer.transfer(); g(4,4,6); o.push(new Int32Array(b2)[1]);
var str=o.join(","), hh=0; for (var c=0;c<str.length;c++) hh=(hh*31+str.charCodeAt(c))>>>0; globalThis.answer = hh;
    "#;
    let program = Engine::specialize(source, "lane-typed-address-store.js").unwrap();
    let mut answers = Vec::new();
    for mode in [
        crate::ExecutionMode::Interpreted,
        crate::ExecutionMode::Compiled,
    ] {
        let mut vm = Vm::new(TestHost::default());
        vm.programs.enable_js_lane_methods();
        vm.set_execution_mode(mode);
        vm.execute(&program).unwrap();
        let global = vm.realm.globals;
        let atom = vm.intern_atom("answer");
        answers.push(vm.own_property(global, atom).and_then(Value::as_number));
    }
    // Node's answer for the same program.
    assert_eq!(answers, [Some(3838761092.0); 2]);
}

#[test]
#[cfg(not(quench_profiled))]
fn typed_lane_recovery_preserves_observable_parameter_updates() {
    let program = Engine::specialize(r#"
      function exposed(value, done) { value=123; if (done) return 0; return globalThis.probe.value; }
      globalThis.probe={ get value() { return exposed.arguments[0]; } };
    "#, "typed-lane-reflected-parameter.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.execute(&program).unwrap();
    let id = function_named(&program, "exposed");
    let body = program.function(id);
    let method = compile_exposed_prefix(&mut vm, &program, id);
    let parameter = usize::from(body.promoted_register(0).expect("promoted parameter"));
    let mut registers = vec![Value::UNDEFINED; usize::from(body.registers)];
    registers[parameter] = Value::integer(111);
    let pc = vm
        .run_lane_method(
            &method,
            false,
            super::super::program_store::ProgramId::MAIN,
            &program,
            registers.as_mut_ptr(),
            Value::UNDEFINED,
            std::ptr::null(),
            std::ptr::null_mut(),
        )
        .caller_pc()
        .expect("caller exit");
    assert!(pc < body.code.len());
    assert_eq!(
        registers[parameter],
        Value::integer(123),
        "f.arguments observes a current parameter even when bytecode no longer reads it"
    );
    call_exposed_through_its_object(&mut vm, &program);
}

/// The native prefix of the function `id`, compiled without call targets.
fn compile_exposed_prefix(
    vm: &mut Vm,
    program: &crate::ResidualProgram,
    id: usize,
) -> crate::vm::engine_types::LaneMethod {
    vm.compile_lane_method(
        program,
        id as u32,
        &|_, _| Vec::new(),
        &|_| (0, 0),
        Vec::new(),
        &[],
    )
    .expect("native prefix")
}

/// Calling `exposed` through its function object still observes the parameter as 123.
fn call_exposed_through_its_object(vm: &mut Vm, program: &crate::ResidualProgram) {
    let atom = vm.intern_atom("exposed");
    let function = vm.own_property(vm.realm.globals, atom).unwrap();
    assert_eq!(
        vm.call_value(program, function, Value::UNDEFINED, &[Value::integer(111)])
            .unwrap(),
        Value::integer(123)
    );
}
