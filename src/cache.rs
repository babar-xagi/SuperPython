//! Persistent state belongs in the selected, trusted output directory.
//! Checksums detect incomplete or damaged files. A bad entry is a miss.
use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Write},
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
};

pub const BUILD_ID: &str = env!("SPY_BUILD_ID");

pub fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

pub fn key(value: &impl Serialize) -> String {
    digest(&serde_json::to_vec(value).expect("serializable compiler input"))
}

pub fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    if !fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let data = fs::read(path).ok()?;
    let (sum, body) = data.split_at_checked(32)?;
    if &Sha256::digest(body)[..] != sum {
        return None;
    }
    serde_json::from_slice(body).ok()
}

// Publish only complete files, even when two builds share a cache. A
// failed writer must never remove another process's in-progress file.
pub fn write(path: &Path, value: &impl Serialize) -> io::Result<()> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let body = serde_json::to_vec(value)?;
    fs::create_dir_all(path.parent().unwrap())?;
    let temp = path.with_extension(format!(
        "tmp-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = fs::File::create_new(&temp)?;
    let publish = || {
        file.write_all(&Sha256::digest(&body))?;
        file.write_all(&body)?;
        drop(file);
        fs::rename(&temp, path)
    };
    let result = publish();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}
