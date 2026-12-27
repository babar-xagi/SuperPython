//! Pin cached proof and code generation formats to the compiler that produced them.
use sha2::{Digest, Sha256};
use std::{env, fs, path::Path};

fn fingerprint(path: &Path, hash: &mut Sha256) {
    if path.is_dir() {
        let mut children: Vec<_> = fs::read_dir(path)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        children.sort();
        for child in children {
            fingerprint(&child, hash);
        }
    } else {
        hash.update(path.as_os_str().as_encoded_bytes());
        hash.update(Sha256::digest(fs::read(path).unwrap()));
    }
}

fn main() {
    let mut hash = Sha256::new();
    for name in ["src", "Cargo.lock", "Cargo.toml", "build.rs"] {
        println!("cargo:rerun-if-changed={name}");
        fingerprint(Path::new(name), &mut hash);
    }
    hash.update(env::var("TARGET").unwrap());
    hash.update(env::var("PROFILE").unwrap());
    println!("cargo:rustc-env=SPY_BUILD_ID={:x}", hash.finalize());
}
