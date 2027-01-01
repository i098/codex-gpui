use std::fs;
use std::path::{Path, PathBuf};

fn collect(dir: &Path, prefix: &str, files: &mut Vec<(String, PathBuf)>) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .unwrap_or_else(|err| panic!("read {}: {err}", dir.display()))
        .map(|entry| entry.unwrap())
        .collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name().into_string().unwrap();
        let rel = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        let path = entry.path();
        if path.is_dir() {
            collect(&path, &rel, files);
        } else {
            files.push((rel, path));
        }
    }
}

fn main() {
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let assets = Path::new(&manifest_dir).join("../../assets");
    let mut files = Vec::new();
    collect(&assets, "", &mut files);
    files.sort_by(|left, right| left.0.cmp(&right.0));
    println!("cargo:rerun-if-changed=../../assets");
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let mut blob = Vec::new();
    let mut entries = Vec::new();
    for (rel, path) in &files {
        println!("cargo:rerun-if-changed=../../assets/{rel}");
        let start = blob.len();
        blob.extend_from_slice(&fs::read(path).unwrap());
        entries.push((rel.clone(), start, blob.len() - start));
    }
    fs::write(out_dir.join("assets.bin"), blob).unwrap();
    let mut index = Vec::new();
    for (rel, start, len) in &entries {
        index.extend_from_slice(&(rel.len() as u32).to_le_bytes());
        index.extend_from_slice(rel.as_bytes());
        index.extend_from_slice(&(*start as u64).to_le_bytes());
        index.extend_from_slice(&(*len as u64).to_le_bytes());
    }
    fs::write(out_dir.join("assets.idx"), index).unwrap();
}
