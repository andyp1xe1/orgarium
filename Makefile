# Targets, by when to run them:
#
#   check            before every pull request: lines, fmt, clippy and test
#   check-all        check, fuzz, test-org and test-corpus
#   clippy-windows   when code behind cfg(windows) or cfg(unix) changes
#   fuzz             the random tests with many cases, on purpose
#   test-org         the comparisons with Org, with ORG_LISP set
#   test-corpus      the checks over real notes in NOTES_CORPUS
#   bench            typing speed, on a quiet machine
#   look             screenshots of the look fixtures, for a person
#   dist             the release package for this OS
#
# `make` alone runs check. Targets run side by side; clippy builds in its
# own target dir so it doesn't wait on the tests' build.
MAKEFLAGS += -j
.PHONY: check lines joins fmt clippy test check-all clippy-windows fuzz test-org test-corpus bench look dist

check: lines joins fmt clippy test

# Every tracked source file stays under 500 lines.
lines:
	@git ls-files -co --exclude-standard '*.rs' '*.el' '*.toml' Makefile | \
	  xargs awk 'FNR == 500 { print FILENAME ": 500+ lines"; bad = 1 } END { exit bad }'

# No path is joined or made from a relative literal holding a /.
joins:
	@if git ls-files -co --exclude-standard 'crates/*.rs' | \
	  xargs grep -nE '\.join\(&?(format!\()?"[^"]*/[^"]*"[),]|(Path::new|PathBuf::from)\("[^/"][^"]*/[^"]*"\)' | grep -vF '.join("/")'; then \
	  echo 'A path made from "a/b" keeps the / on Windows: join each part, or use testkit::under.' >&2; exit 1; fi

fmt:
	cargo fmt --all -- --check

clippy:
	CARGO_TARGET_DIR=$${CARGO_TARGET_DIR:-target}/clippy cargo clippy --workspace --all-targets --all-features --locked -- -D warnings

# Fixed inputs and seeds: a random test tries its few quick cases.
test:
	cargo test --workspace --all-features --locked --no-fail-fast

# Everything that checks, including the notes that still fail.
check-all: check fuzz test-org test-corpus

# Clippy for Windows, from Linux. GPUI needs llvm-rc for its Windows
# resources; a versioned LLVM in /usr/lib is used when llvm-rc is not on PATH.
clippy-windows:
	@rustup target list --installed | grep -qx x86_64-pc-windows-msvc || \
	  { echo 'Run: rustup target add x86_64-pc-windows-msvc' >&2; exit 1; }
	@PATH="$$PATH:$$(ls -d /usr/lib/llvm-*/bin 2>/dev/null | sort -V | tail -n 1)"; \
	  command -v llvm-rc >/dev/null || { echo 'Install LLVM so that llvm-rc is on PATH.' >&2; exit 1; }; \
	  CARGO_TARGET_DIR=$${CARGO_TARGET_DIR:-target}/windows cargo clippy --workspace --all-targets \
	    --all-features --locked --target x86_64-pc-windows-msvc -- -D warnings

# Every test, the random ones with their many deep cases, in an optimized
# build that keeps debug assertions and overflow checks. Set FUZZ_SEED for
# new inputs, FUZZ_CASES for a count of your own.
fuzz:
	FUZZ_DEEP=1 CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true \
	  CARGO_TARGET_DIR=$${CARGO_TARGET_DIR:-target}/fuzz \
	  cargo test --release --workspace --all-features --locked --no-fail-fast

# What Org itself reads and writes, against the pinned release in ORG_LISP
# (docs/dev/development.org says how to get it).
test-org:
	@test -f "$$ORG_LISP/org.el" || { echo 'Set ORG_LISP to the lisp folder of Org 9.8.13 (docs/dev/development.org).' >&2; exit 1; }
	cargo test -p org-syntax -p org-text -p org-lint --all-features --locked --no-fail-fast -- --ignored emacs_

# The opt-in checks over the folders in NOTES_CORPUS.
test-corpus:
	@test -n "$$NOTES_CORPUS" || { echo 'Set NOTES_CORPUS to one or more folders of Org notes.' >&2; exit 1; }
	cargo test -p org-syntax -p notebook -p note-page -p app --test checks --test corpus --bin orgarium \
		--all-features --locked --no-fail-fast -- --ignored corpus_

# Typing speed in a release build, as a table, held to strict budgets in
# a frame.
bench:
	cargo test --release -p note-page -p org-text --all-features --locked --no-fail-fast -- --ignored bench_ --nocapture

# Render the notes in crates/page/look/shots to target/look/*.png in a
# private Xvfb display.
look:
	crates/page/look/look.sh

# The release package for this OS in target/dist: the Linux tarball, or the
# Windows installer. See the script for what each needs.
ifeq ($(OS),Windows_NT)
dist:
	pwsh packaging/windows/dist.ps1
else
dist:
	packaging/linux/dist.sh
endif
