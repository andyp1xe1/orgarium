use crate::{Rng, random, skipped};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Input {
    pub name: String,
    pub text: String,
    pub(crate) private: bool,
}

impl Input {
    pub fn public(name: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            text: text.into(),
            private: false,
        }
    }
}

pub fn root() -> PathBuf {
    crate::under(Path::new(env!("CARGO_MANIFEST_DIR")), "../..")
}

pub fn fixed() -> Vec<Input> {
    read_all(org_files(
        &crate::under(&root(), "crates/testkit/fixed"),
        false,
    ))
}

pub fn notes() -> Vec<Input> {
    let mut paths: Vec<_> = corpus_roots()
        .iter()
        .flat_map(|dir| org_files(dir, true))
        .collect();
    paths.sort();
    paths.dedup();
    paths
        .into_iter()
        .enumerate()
        .map(|(i, path)| {
            let name = format!("real note {}", i + 1);
            let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{name}: {e}"));
            Input {
                name,
                text,
                private: true,
            }
        })
        .collect()
}

pub fn corpus_roots() -> Vec<PathBuf> {
    let Some(roots) = std::env::var_os("NOTES_CORPUS").filter(|r| !r.is_empty()) else {
        skipped("real notes", "NOTES_CORPUS is not set");
        return Vec::new();
    };
    let roots: Vec<_> = std::env::split_paths(&roots)
        .filter(|dir| !dir.as_os_str().is_empty())
        .collect();
    assert!(!roots.is_empty(), "NOTES_CORPUS contains no folders");
    for (i, dir) in roots.iter().enumerate() {
        assert!(dir.is_dir(), "NOTES_CORPUS entry {} is not a folder", i + 1);
    }
    roots
}

pub fn random_documents(seed: u64, n: usize) -> impl Iterator<Item = Input> {
    random_documents_from(seeds(), seed, n)
}

pub fn random_documents_from(
    seeds: Vec<String>,
    seed: u64,
    n: usize,
) -> impl Iterator<Item = Input> {
    let mut rng = Rng::new(seed);
    let fuzz = crate::rng::fuzz_seed();
    (0..n).map(move |case| {
        let text = if rng.one_in(2) {
            random::document(&mut rng, 30)
        } else {
            let mut joined = String::new();
            for _ in 0..1 + rng.below(4) {
                joined.push_str(&seeds[rng.below(seeds.len())]);
                joined.push_str(&random::insertion(&mut rng, &seeds));
            }
            random::mutate(&mut rng, &joined, &seeds)
        };
        Input::public(
            format!("random case {case} of seed {seed} (FUZZ_SEED={fuzz})"),
            text,
        )
    })
}

pub fn seeds() -> Vec<String> {
    seeds_of(fixed())
}

fn seeds_of(files: Vec<Input>) -> Vec<String> {
    let examples = fixed().into_iter().map(|i| i.text);
    examples
        .chain(files.into_iter().flat_map(|input| {
            input
                .text
                .split_inclusive("\n\n")
                .filter(|piece| !piece.trim().is_empty())
                .map(str::to_owned)
                .collect::<Vec<_>>()
        }))
        .collect()
}

fn read_all(paths: Vec<PathBuf>) -> Vec<Input> {
    paths
        .into_iter()
        .map(|p| Input::public(p.display().to_string(), read(&p)))
        .collect()
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn org_files(dir: &Path, private: bool) -> Vec<PathBuf> {
    let mut out = Vec::new();
    walk(dir, private, &mut out);
    out.sort();
    out
}

fn walk(dir: &Path, private: bool, out: &mut Vec<PathBuf>) {
    let location = if private {
        "a private corpus folder".into()
    } else {
        dir.to_string_lossy()
    };
    let entries =
        std::fs::read_dir(dir).unwrap_or_else(|e| panic!("could not read {location}: {e}"));
    for entry in entries {
        let entry = entry.unwrap_or_else(|e| panic!("could not list {location}: {e}"));
        let path = entry.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if name.starts_with('.') || name == "node_modules" {
            continue;
        }
        let kind = entry
            .file_type()
            .unwrap_or_else(|e| panic!("could not inspect a file in {location}: {e}"));
        if kind.is_dir() {
            walk(&path, private, out);
        } else if kind.is_file() && path.extension().is_some_and(|e| e == "org") {
            out.push(path);
        }
    }
}
