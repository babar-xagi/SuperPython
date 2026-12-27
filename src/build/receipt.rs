//! A receipt binds the last successful link to the source snapshot,
//! selected tools, ordered object contents and executable bytes.
use super::*;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, env};

#[derive(Serialize, Deserialize)]
pub(super) struct Receipt {
    pub revision: String,
    pub tools: String,
    pub with_cc: bool,
    pub versions: BTreeMap<String, String>,
    pub functions: Vec<String>,
    pub objects: Vec<(String, String)>,
    pub binary: String,
}

// Include path and inode change time so switching PATH or replacing a
// tool in place invalidates the fast path, even with the same filename.
pub(super) fn tools(arm: bool, with_cc: bool) -> Option<String> {
    let names: &[&str] = if arm {
        &["zig"]
    } else if with_cc {
        &["as", "ld", "gcc"]
    } else {
        &["as", "ld"]
    };
    let path = env::var_os("PATH")?;
    let mut stamps = BTreeMap::new();
    for &name in names {
        let p = env::split_paths(&path)
            .map(|dir| dir.join(name))
            .find(|p| executable(p))?;
        let p = p.canonicalize().ok()?;
        let m = fs::metadata(&p).ok()?;
        #[cfg(unix)]
        let identity = {
            use std::os::unix::fs::MetadataExt;
            (
                m.dev(),
                m.ino(),
                m.len(),
                m.mtime(),
                m.mtime_nsec(),
                m.ctime(),
                m.ctime_nsec(),
            )
        };
        #[cfg(not(unix))]
        let identity = (m.len(), m.modified().ok()?);
        stamps.insert(name, (p.to_str()?.to_owned(), identity));
    }
    let vars = [
        "PATH",
        "COMPILER_PATH",
        "GCC_EXEC_PREFIX",
        "LIBRARY_PATH",
        "SOURCE_DATE_EPOCH",
        "ZIG_LIB_DIR",
        "LD_LIBRARY_PATH",
    ]
    .map(env::var_os);
    Some(cache::key(&(stamps, vars)))
}

fn executable(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 == 0 {
            return false;
        }
    }
    meta.is_file()
}

pub(super) fn binary_matches(folder: &Path, receipt: &Receipt) -> bool {
    let binary = folder.join("program");
    executable(&binary) && regular_digest(&binary).as_ref() == Some(&receipt.binary)
}
pub(super) fn matches(folder: &Path, receipt: &Receipt) -> bool {
    binary_matches(folder, receipt)
        && receipt.objects.iter().all(|(id, expected)| {
            id.len() == 64
                && id.bytes().all(|c| c.is_ascii_hexdigit())
                && regular_digest(&folder.join("objects").join(format!("{id}.o"))).as_ref()
                    == Some(expected)
        })
}

pub(super) fn regular_digest(path: &Path) -> Option<String> {
    if !fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    Some(cache::digest(&fs::read(path).ok()?))
}
