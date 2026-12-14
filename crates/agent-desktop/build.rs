use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

fn walk_and_stamp(path: &Path, acc: &mut u64) {
    println!("cargo:rerun-if-changed={}", path.display());
    if let Ok(entries) = fs::read_dir(path) {
        let mut children: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        children.sort();
        for child in children {
            if child.is_dir() {
                walk_and_stamp(&child, acc);
            } else {
                println!("cargo:rerun-if-changed={}", child.display());
                if let Ok(meta) = fs::metadata(&child) {
                    let len = meta.len();
                    let mtime = meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_secs() ^ u64::from(d.subsec_nanos()));
                    *acc = acc
                        .wrapping_mul(6_364_136_223_846_793_005)
                        .wrapping_add(len ^ mtime);
                }
            }
        }
    }
}

fn main() {
    let mut stamp: u64 = 14_695_981_039_346_656_037;
    walk_and_stamp(Path::new("frontend/dist"), &mut stamp);
    walk_and_stamp(Path::new("icons"), &mut stamp);
    println!("cargo:rustc-env=DARKHORSE_FRONTEND_STAMP={stamp:016x}");
    tauri_build::build();
}
