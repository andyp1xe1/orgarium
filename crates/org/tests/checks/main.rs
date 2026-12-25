mod blocks;
mod chars;
mod element;
mod emacs;
mod exceptions;
mod oracle;
mod parse;

use emacs::{AlignedAsEmacs, SameAsEmacs};
use testkit::emacs::Emacs;
use testkit::{Check, Each, Input, Rng, cases, random, run, skipped};

const RANDOM: usize = 6000;
const RANDOM_EMACS: usize = 600;

fn parser_checks(what: &str, inputs: impl IntoIterator<Item = Input>) {
    run(
        &format!("{what}: parser checks"),
        inputs,
        &mut Each(parse::check_document),
    );
}

fn emacs_checks(what: &str, inputs: &[Input], private: bool) {
    emacs_check(
        &format!("{what}: same as org-element"),
        inputs.to_vec(),
        |emacs| SameAsEmacs(emacs.private(private)),
    );
    emacs_check(
        &format!("{what}: tables as org-table-align"),
        inputs.to_vec(),
        |emacs| AlignedAsEmacs(emacs.private(private)),
    );
}

fn emacs_check<C: Check>(
    what: &str,
    inputs: impl IntoIterator<Item = Input>,
    check: impl FnOnce(Emacs) -> C,
) {
    match Emacs::find() {
        Ok(emacs) => run(what, inputs, &mut check(emacs)),
        Err(why) => skipped(what, &why),
    }
}

#[test]
fn fixed_examples_pass_the_parser_checks() {
    parser_checks("fixed examples", testkit::fixed());
}

#[test]
fn random_documents_pass_the_parser_checks() {
    parser_checks(
        "random documents",
        testkit::random_documents(1, cases(RANDOM, 20 * RANDOM)),
    );
}

#[test]
#[ignore = "compares with Org; make test-org"]
fn emacs_reads_the_fixed_examples_as_we_do() {
    emacs_checks("fixed examples", &testkit::fixed(), false);
}

#[test]
#[ignore = "compares with Org; make test-org"]
fn emacs_reads_random_documents_as_we_do() {
    emacs_check(
        "random documents: same as org-element",
        testkit::random_documents(7, cases(RANDOM_EMACS, 10 * RANDOM_EMACS)),
        SameAsEmacs,
    );
}

fn nested_inputs(seed: u64, n: usize) -> Vec<Input> {
    let mut rng = Rng::new(seed);
    (0..n)
        .map(|case| {
            let name = format!("nested case {case} of seed {seed}");
            Input::public(name, random::nested(&mut rng, 11))
        })
        .collect()
}

#[test]
#[ignore = "compares with Org; make test-org"]
fn emacs_reads_random_nested_elements_as_we_do() {
    emacs_check(
        "nested elements: same as org-element",
        nested_inputs(11, cases(2000, 24_000)),
        SameAsEmacs,
    );
}

#[test]
#[ignore = "compares with Org; make test-org"]
fn emacs_aligns_random_tables_as_we_do() {
    emacs_check(
        "random documents: tables as org-table-align",
        testkit::random_documents(7, cases(RANDOM_EMACS, 10 * RANDOM_EMACS)),
        AlignedAsEmacs,
    );
}

#[test]
#[ignore = "real notes; make test-corpus"]
fn corpus_notes_pass_the_parser_checks() {
    parser_checks("real notes", testkit::notes());
}

#[test]
#[ignore = "real notes; make test-corpus"]
fn corpus_notes_read_as_org_element_reads_them() {
    emacs_checks("real notes", &testkit::notes(), true);
}

fn inline_inputs(seed: u64, documents: bool) -> impl Iterator<Item = Input> {
    let mut rng = Rng::new(seed);
    (0..cases(3000, 60_000)).map(move |case| {
        let text = match rng.below(2 + usize::from(documents)) {
            0 => random::line(&mut rng),
            1 => random::inline(&mut rng),
            _ => random::document(&mut rng, 3),
        };
        Input::public(format!("inline case {case} of seed {seed}"), text)
    })
}

#[test]
fn random_inline_text_scans() {
    run(
        "inline text",
        inline_inputs(3, true),
        &mut Each(parse::inline_holds),
    );
}
