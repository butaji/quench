//! Node child-process conformance tests: fs read.

use super::*;

const OVERSIZED_READ_FILE_RETURNS_NODE_RANGE_ERROR_WITHOUT_ALLOCATING_SOURCE: &str = r#"const fs=require('fs');
function record(error){console.log(error.name,error.code,error.message)}
try{fs.readFileSync('large')}catch(error){record(error)}
fs.readFile('large',error=>record(error));
fs.promises.readFile('large').catch(error=>record(error));
console.log(fs.readFileSync('small','utf8'));
"#;

#[test]
fn oversized_read_file_returns_node_range_error_without_allocating() {
    let directory = tempfile::tempdir().unwrap();
    let file = std::fs::File::create(directory.path().join("large")).unwrap();
    file.set_len(i32::MAX as u64 + 1).unwrap();
    std::fs::write(directory.path().join("small"), b"small").unwrap();
    let observations = compare_node_command(
        |command| {
            command.current_dir(directory.path()).args([
                "-e",
                OVERSIZED_READ_FILE_RETURNS_NODE_RANGE_ERROR_WITHOUT_ALLOCATING_SOURCE,
            ]);
        },
        Duration::from_secs(5),
    );
    let mut lines = observations.map(|observation| {
        String::from_utf8(observation.stdout)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    });
    for lines in &mut lines {
        lines.sort();
    }
    assert_eq!(lines[0], lines[1]);
}
regression!(read_file_sync_accepts_file_urls_and_uses_url_validation);

#[cfg(unix)]
#[test]
fn read_file_preserves_raw_paths_descriptor_positions_and_utf8_conversion_boundaries() {
    use std::os::unix::ffi::OsStringExt;
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory
            .path()
            .join(std::ffi::OsString::from_vec(vec![0xff])),
        b"raw-\xff-text",
    )
    .unwrap();
    std::fs::write(directory.path().join("plain"), b"plain-data").unwrap();
    let source = format!(
        "const directory={:?};\n",
        directory.path().to_str().unwrap()
    ) + r#"
const fs=require('node:fs'),assert=require('node:assert'),out=[];
const raw=Buffer.concat([Buffer.from(directory+'/'),Buffer.from([255])]),n=raw.length;
const pathMarker={};raw.toString=()=>{throw pathMarker};for(const encoding of [undefined,'utf8'])assert.throws(()=>fs.readFileSync(raw,encoding),e=>e===pathMarker);delete raw.toString;
for(const path of [raw,(()=>{const b=new Uint8Array(n+2);b.set(raw,1);return b.subarray(1,-1)})()]){out.push(Array.from(fs.readFileSync(path)),fs.readFileSync(path,'utf8'));}
for(const encoding of ['',null,'buffer']){try{const value=fs.readFileSync(directory+'/plain',encoding);out.push([encoding,Buffer.isBuffer(value),typeof value])}catch(e){out.push([encoding,e.name,e.code,e.message])}}
const original=Buffer.prototype.toString;
try{Buffer.prototype.toString=function(encoding){return 'public-buffer-hook:'+encoding};out.push(fs.readFileSync(raw,'utf8'),fs.readFileSync(raw,'utf-8'),fs.readFileSync(raw,'UTF8'));}finally{Buffer.prototype.toString=original;}
const fd=fs.openSync(directory+'/plain','r');try{const b=Buffer.alloc(1);assert.strictEqual(fs.readSync(fd,b,0,1,null),1);out.push(fs.readFileSync(fd,'utf8'),Array.from(fs.readFileSync(fd)),fs.fstatSync(fd).size);assert.strictEqual(fs.readSync(fd,b,0,1,0),1);assert.strictEqual(b[0],112);}finally{fs.closeSync(fd);}
for(const input of [-1,fd,2147483648,1.5])for(const encoding of [undefined,'utf8']){try{fs.readFileSync(input,encoding);assert.fail('accepted invalid input')}catch(e){out.push([input===fd?'closed':input,encoding??null,e.name,e.code,e.syscall??null,e.message,Reflect.ownKeys(e).filter(k=>k!=='stack')]);}}
for(const path of ['a\0b',Buffer.from([97,0,98]),new Uint8ClampedArray([47]),'']){try{fs.readFileSync(path)}catch(e){out.push([e.name,e.code,e.syscall??null,e.path??null,e.message]);}}
console.log(JSON.stringify(out));
"#;
    compare_node_stream_source(&source);
}
regression!(read_file_options_flags_and_getter_order_match_node_policy);
regression!(read_file_supplied_buffers_factories_aliases_and_cleanup_match_node);
regression!(read_sync_copies_raw_bytes_without_public_set_or_metadata_hooks);
regression!(read_sync_overloads_validation_order_and_bigint_positions_match_node);
regression!(read_file_unknown_size_supplied_buffer_errors_preserve_node_prototypes);

#[cfg(unix)]
regression!(read_sync_positional_directory_errors_preserve_kernel_errno);

#[test]
fn file_handle_read_parameters_preserve_defaults_options_getter_order_and_result_prototype() {
    compare_node_stream_source(include_str!(
        "../../node-tests/test-file-handle-read-parameters.js"
    ));
}

#[test]
fn read_file_before_buffer_keeps_node_buffer_semantics() {
    // Expected outputs are Node v26.12.0's, the pinned library's release.
    let directory = buffer_parity_directory();
    let entry = directory.path().join("parity.cjs");
    buffer_prototype_cases(&entry);
    buffer_property_cases(&entry);
}

/// The prototype and constructor cases of the buffer parity program.
fn buffer_prototype_cases(entry: &std::path::Path) {
    check_buffer_cases(
        entry,
        &[
            ("proto", r#"true true true\ntrue true true"#),
            ("ctor-first", r#"true Buffer Buffer"#),
            (
                "pool",
                r#"7684 65600 0 100000 0 65600\ntrue 7688\ntrue 56\ntransfer TypeError"#,
            ),
            (
                "inspect",
                r#"<Buffer 00 0\n100 acc,true,false, data,true,true,true data,false,true,true"#,
            ),
            (
                "desc-first",
                r#"acc,true,false, acc,true,false, data,true,true,true data,true,true,true\n97"#,
            ),
            ("write-first", r#"mine mine 79"#),
            ("delete-first", r#"function false 95"#),
            ("define-first", r#"data,false,true,false 1 94"#),
            ("buffer-first", r#"function true 97 true"#),
            ("parent", r#"true true"#),
            ("freeze", r#"true function 97"#),
        ],
    );
}

/// The property, inspection and stream cases of the buffer parity program.
fn buffer_property_cases(entry: &std::path::Path) {
    check_buffer_cases(
        entry,
        &[
            (
                "forin",
                r#"95 ["readBigUInt64LE","readBigUInt64BE","readBigUint64LE"] ["swap32","swap64","toLocaleString"]"#,
            ),
            (
                "sym",
                r#"function true ["Symbol(nodejs.util.inspect.custom)"]"#,
            ),
            ("stream-first", r#"function 00010203 true 97"#),
        ],
    );
}

/// Runs each case of the buffer parity program and checks its output against Node's.
fn check_buffer_cases(entry: &std::path::Path, cases: &[(&str, &str)]) {
    for &(case, expected) in cases {
        assert_eq!(
            run_quench(entry, &[case]),
            format!("{}\n", expected.replace("\\n", "\n")),
            "{case}"
        );
    }
}
