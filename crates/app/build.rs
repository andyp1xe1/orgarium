//! GPUI loads icon resource 1 for its windows.
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    let dir = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap())
        .join("..")
        .join("..")
        .join("packaging")
        .join("windows");
    for file in ["orgarium.rc", "orgarium.ico"] {
        println!("cargo:rerun-if-changed={}", dir.join(file).display());
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile(
            dir.join("orgarium.rc"),
            embed_resource::ParamsIncludeDirs([&dir]),
        )
        .manifest_optional()
        .unwrap();
    }
    stamp();
}

/// `SOURCE_DATE_EPOCH`, when set, keeps packaged builds reproducible.
fn stamp() {
    let git = |args: &[&str]| {
        let out = Command::new("git").args(args).output().ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    };
    let commit = git(&["rev-parse", "--short=7", "HEAD"]).unwrap_or_default();
    for path in ["HEAD", "refs/heads"] {
        if let Some(p) = git(&["rev-parse", "--git-path", path]) {
            println!("cargo:rerun-if-changed={p}");
        }
    }
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    let built = std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or_else(|| {
            let now = SystemTime::now().duration_since(UNIX_EPOCH);
            now.map(|d| d.as_secs()).unwrap_or(0)
        });
    println!("cargo:rustc-env=ORGARIUM_COMMIT={commit}");
    println!("cargo:rustc-env=ORGARIUM_BUILT={built}");
}
