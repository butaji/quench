    if let Ok(group) = std::env::var("EXPAND") {
        return seed_thread().spawn(move || {
            fn add(files: &mut Vec<String>, group: &str) -> Result<(),String> {
                if group.ends_with(".qc") {
                    if !files.iter().any(|f| f == group) { files.push(group.to_owned()); }
                } else {
                    let children = kernel::files(group)?;
                    if children.is_empty() { return Err(format!("unknown group {group}")); }
                    for child in children { add(files, &child)?; }
                }
                Ok(())
            }
            fn folder(dir: &str, prefix: &str) -> Vec<String> {
                let mut files = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path().display().to_string())
                    .filter(|s| s.ends_with(".qc") && s.starts_with(prefix)).collect::<Vec<_>>();
                files.sort();
                files
            }
            let mut files = vec![];
            if group == "js" {
                let mut lone = vec![];
                add(&mut lone, "js-lib")?;
                add(&mut files, "qc/kernel/lang.qc")?;
                add(&mut files, "qc/kernel/lib/f64.qc")?;
                for f in folder("qc/kernel/lib", "") {
                    if !lone.contains(&f) { add(&mut files, &f)?; }
                }
            }
            for g in group.split_whitespace() { add(&mut files, g)?; }
            if group == "js" {
                for f in folder("qc/kernel", "qc/kernel/js-") { add(&mut files, &f)?; }
            }
            if let Ok(report) = std::env::var("MANIFEST") {
                std::fs::write(report, files.join("\n")+"\n").map_err(|e| e.to_string())?;
            }
            let texts = files.iter().map(|f| source(f)).collect::<Result<Vec<_>, String>>()?;
            let entry = std::env::var("ENTRY").map_err(|_| "Set ENTRY to an experimental QC term.".to_string())?;
            let m = kernel::Mem::new();
            let forms = texts.iter().chain([&entry]).map(|t| read(&m, t.as_bytes())).collect::<Result<Vec<_>, _>>()?.concat();
            let program = expanded(&format!("({})", forms.into_iter().map(write).collect::<Vec<_>>().join(" ")))?;
            if std::env::var_os("RUN").is_some() {
                println!("{}", run_source(program.as_bytes(), write)?);
            } else {
                println!("{program}");
            }
            Ok::<(),String>(())
        }).map_err(|e| e.to_string())?.join().map_err(|_| "expansion panicked".to_owned())?;
    }
