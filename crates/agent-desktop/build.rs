use std::fs;
use std::path::Path;

fn emit_rerun_recursive(path: &Path) {
    println!("cargo:rerun-if-changed={}", path.display());
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            let child = entry.path();
            if child.is_dir() {
                emit_rerun_recursive(&child);
            } else {
                println!("cargo:rerun-if-changed={}", child.display());
            }
        }
    }
}

fn main() {
    emit_rerun_recursive(Path::new("frontend/dist"));
    emit_rerun_recursive(Path::new("icons"));
    tauri_build::build();
}
