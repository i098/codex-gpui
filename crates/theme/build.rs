use std::fmt::Write as _;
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
    let mut code = String::new();
    code.push_str("pub struct Assets;\n\n");
    code.push_str("impl Assets {\n");
    code.push_str("    pub fn get(path: &str) -> Option<Cow<'static, [u8]>> {\n");
    code.push_str("        let index = ASSETS\n");
    code.push_str("            .binary_search_by(|entry| entry.0.cmp(path))\n");
    code.push_str("            .ok()?;\n");
    code.push_str("        let (_, start, len) = ASSETS[index];\n");
    code.push_str("        Some(Cow::Borrowed(&BLOB[start..start + len]))\n");
    code.push_str("    }\n\n");
    code.push_str("    pub fn iter() -> impl Iterator<Item = Cow<'static, str>> {\n");
    code.push_str("        ASSETS.iter().map(|entry| Cow::Borrowed(entry.0))\n");
    code.push_str("    }\n");
    code.push_str("}\n\n");
    code.push_str(
        "static BLOB: &[u8] = include_bytes!(concat!(env!(\"OUT_DIR\"), \"/assets.bin\"));\n\n",
    );
    code.push_str("static ASSETS: &[(&str, usize, usize)] = &[\n");
    for (rel, start, len) in entries {
        writeln!(code, "    ({rel:?}, {start}, {len}),").unwrap();
    }
    code.push_str("];\n");
    fs::write(out_dir.join("assets.rs"), code).unwrap();
}
