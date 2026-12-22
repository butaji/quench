
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};

const MAGIC: &[u8; 8] = b"QNCHIMG1";
const WORD: usize = 8;

pub fn pack(out: &str, seed: &str, programs: &[(String, String)]) -> Result<(), String> {
    let mut bytes = std::fs::read(seed).map_err(|e| format!("{seed}: {e}"))?;
    let start = bytes.len();
    for (ext, file) in programs {
        let program = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
        bytes.extend_from_slice(ext.as_bytes());
        bytes.push(0);
        bytes.extend_from_slice(&(program.len() as u64).to_le_bytes());
        bytes.extend_from_slice(&program);
    }
    bytes.extend_from_slice(&((bytes.len() - start) as u64).to_le_bytes());
    bytes.extend_from_slice(MAGIC);
    let tmp = format!("{out}.tmp-{}", std::process::id());
    std::fs::write(&tmp, &bytes).map_err(|e| format!("{tmp}: {e}"))?;
    std::fs::set_permissions(&tmp, <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o755)).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, out).map_err(|e| format!("{out}: {e}"))
}

pub fn program(exe: &str, ext: &str) -> Result<Option<std::io::Take<BufReader<std::fs::File>>>, String> {
    let mut f = std::fs::File::open(exe).map_err(|e| format!("{exe}: {e}"))?;
    let mut tail = [0u8; 2 * WORD];
    if f.seek(SeekFrom::End(-(2 * WORD as i64))).is_err() || f.read_exact(&mut tail).is_err() || &tail[WORD..] != MAGIC {
        return Ok(None);
    }
    let mut left = u64::from_le_bytes(tail[..WORD].try_into().expect("a word"));
    let end = f.stream_position().map_err(|e| e.to_string())?;
    let start = end.checked_sub(tail.len() as u64).and_then(|at| at.checked_sub(left)).ok_or("image: invalid archive length")?;
    f.seek(SeekFrom::Start(start)).map_err(|e| e.to_string())?;
    let mut f = BufReader::new(f);
    while left > 0 {
        let mut name = Vec::new();
        (&mut f).take(left).read_until(0, &mut name).map_err(|e| e.to_string())?;
        if name.pop() != Some(0) {
            return Err("image: unterminated program name".into());
        }
        let mut word = [0u8; WORD];
        f.read_exact(&mut word).map_err(|e| e.to_string())?;
        let n = u64::from_le_bytes(word);
        left = left.checked_sub(name.len() as u64 + 1 + WORD as u64)
            .and_then(|remaining| remaining.checked_sub(n)).ok_or("image: a program runs past the end")?;
        if name.split(|&b| b == b' ').any(|w| w == ext.as_bytes()) {
            return Ok(Some(f.take(n)));
        }
        f.seek(SeekFrom::Current(n as i64)).map_err(|e| e.to_string())?;
    }
    Ok(None)
}
