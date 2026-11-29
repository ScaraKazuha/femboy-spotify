//! Lists the pictures in art/icons while the interface is built, so the page knows
//! which drop-in pictures exist without asking for each file at every start
//! (see `ART` in src/icons.rs).

use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // a directory: cargo looks at every file in it
    println!("cargo:rerun-if-changed=art/icons");
    let mut names: Vec<String> = fs::read_dir("art/icons")
        .map(|dir| {
            dir.filter_map(|f| {
                let path = f.ok()?.path();
                let png = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("png"));
                if png { Some(path.file_stem()?.to_str()?.to_string()) } else { None }
            })
            .collect()
        })
        .unwrap_or_default();
    // sorted: the page looks names up with a binary search
    names.sort();
    names.dedup();
    let list: Vec<String> = names.iter().map(|n| format!("{n:?}")).collect();
    let out = Path::new(&env::var("OUT_DIR").expect("OUT_DIR")).join("art.rs");
    fs::write(out, format!("pub const ART: &[&str] = &[{}];\n", list.join(", "))).expect("could not write art.rs");
}
