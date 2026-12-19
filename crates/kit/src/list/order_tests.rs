use super::LiveOrder;
use std::cmp::Ordering;

type Order = LiveOrder<String>;
type Case = (
    &'static str,
    &'static [&'static str],
    Step,
    &'static [&'static str],
    bool,
);
type Step = fn(&mut Order) -> bool;

fn order(keys: &[&str]) -> Order {
    let mut order = Order::default();
    order.set(keys.iter().map(|k| k.to_string()));
    order
}

fn parent(key: &str) -> &str {
    key.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn name(key: &str) -> &str {
    key.rsplit_once('/').map_or(key, |(_, name)| name)
}

fn by_name(a: &String, b: &String) -> Ordering {
    name(a).cmp(name(b)).then(a.cmp(b))
}

fn siblings<K: AsRef<str>>(a: &K, b: &K) -> bool {
    parent(a.as_ref()) == parent(b.as_ref())
}

fn any(_: &String, _: &String) -> bool {
    true
}

fn moved(from: &str, to: &str) -> impl Fn(&String) -> Option<String> {
    let (from, to) = (from.to_string(), to.to_string());
    move |k| {
        let rest = k.strip_prefix(&from)?;
        (rest.is_empty() || rest.starts_with('/')).then(|| format!("{to}{rest}"))
    }
}

fn owned(keys: &[&str]) -> Vec<String> {
    keys.iter().map(|k| k.to_string()).collect()
}

#[test]
fn keys_stay_where_they_are_until_added_removed_or_sorted_again() {
    let cases: [Case; 10] = [
        (
            "a pure update leaves the order alone",
            &["c", "a", "b"],
            |o| {
                o.apply(owned(&[]), owned(&["a"]), any, by_name);
                true
            },
            &["c", "a", "b"],
            true,
        ),
        (
            "a single move keeps its place",
            &["a", "b", "c"],
            |o| o.rekey_with(moved("b", "z")),
            &["a", "z", "c"],
            true,
        ),
        (
            "a folder move keeps every note's place",
            &["f/a", "g/b", "f/sub/c", "fa"],
            |o| o.rekey_with(moved("f", "h")),
            &["h/a", "g/b", "h/sub/c", "fa"],
            true,
        ),
        (
            "a key mapped to none stays",
            &["a", "b"],
            |o| o.rekey_with(|_| None),
            &["a", "b"],
            false,
        ),
        (
            "a batch removes and adds where each sorts",
            &["a", "c", "e"],
            |o| {
                o.apply(owned(&["c", "x"]), owned(&["d", "b", "d"]), any, by_name);
                true
            },
            &["a", "b", "d", "e"],
            true,
        ),
        (
            "a key lands before the first that sorts after it",
            &["a", "c"],
            |o| {
                o.insert_among("b".into(), any, by_name);
                o.insert_among("z".into(), any, by_name);
                o.insert_among("a".into(), any, by_name);
                true
            },
            &["a", "b", "c", "z"],
            true,
        ),
        (
            "an edit in another folder does not move a new note among its siblings",
            &["y/m", "x/a", "x/c"],
            |o| {
                o.insert_among("x/b".into(), siblings, by_name);
                true
            },
            &["y/m", "x/a", "x/b", "x/c"],
            true,
        ),
        (
            "sorting again restores the order",
            &["c", "a", "b"],
            |o| {
                o.resort(by_name);
                true
            },
            &["a", "b", "c"],
            true,
        ),
        (
            "a removed key goes and an absent one changes nothing",
            &["a", "b", "c"],
            |o| o.remove(&"b".into()) && !o.remove(&"x".into()),
            &["a", "c"],
            true,
        ),
        (
            "a move onto a key already there keeps one",
            &["a", "b"],
            |o| o.rekey_with(moved("a", "b")),
            &["b"],
            true,
        ),
    ];
    for (case, start, step, want, answer) in cases {
        let mut o = order(start);
        assert_eq!(step(&mut o), answer, "{case}");
        assert_eq!(o.keys(), owned(want), "{case}");
        assert_eq!(o.positions.len(), o.keys.len(), "{case}");
        for (ix, key) in o.keys().iter().enumerate() {
            assert_eq!(o.positions.get(key), Some(&ix), "{case}: {key}");
        }
    }
}

#[test]
fn a_reset_sorts_and_an_empty_order_says_so() {
    let mut o = Order::default();
    assert!(o.is_empty());
    o.reset(owned(&["b", "c", "a"]), by_name);
    assert_eq!(o.keys(), owned(&["a", "b", "c"]));
    assert!(o.contains(&"c".into()) && !o.contains(&"d".into()));
}

fn consistent(o: &Order, what: &str) {
    let unique: std::collections::HashSet<_> = o.keys.iter().collect();
    assert_eq!(
        unique.len(),
        o.keys.len(),
        "{what}: duplicate keys {:?}",
        o.keys
    );
    assert_eq!(
        o.positions.len(),
        o.keys.len(),
        "{what}: {:?} vs {:?}",
        o.keys,
        o.positions
    );
    for (ix, key) in o.keys.iter().enumerate() {
        assert_eq!(o.positions.get(key), Some(&ix), "{what}: {key}");
    }
}

#[test]
fn a_repeated_key_is_kept_once_by_set() {
    let mut o = Order::default();
    o.set(owned(&["a", "b", "a"]));
    assert!(o.remove(&"a".into()));
    assert_eq!(
        (o.keys(), o.contains(&"a".into())),
        (&owned(&["b"])[..], false),
        "a removed key stays listed"
    );
}

#[test]
fn a_repeated_key_is_kept_once_by_reset() {
    let mut o = Order::default();
    o.reset(owned(&["b", "a", "b"]), by_name);
    consistent(&o, "reset");
}

#[test]
fn random_steps_keep_keys_and_positions_together() {
    let universe = ["a", "b", "c", "d", "x/a", "x/b", "x/c", "y/a", "y/b", "e"];
    let mut seed: u64 = 0x2545F4914F6CDD1D;
    let mut next = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    for round in 0..2000 {
        let mut o = Order::default();
        let mut model: Vec<String> = Vec::new();
        let start: Vec<String> = {
            let mut v: Vec<String> = universe.iter().map(|s| s.to_string()).collect();
            v.retain(|_| next(2) == 0);
            v
        };
        o.set(start.clone());
        model.extend(start);
        for step in 0..20 {
            let what = format!("round {round} step {step}");
            let k = universe[next(universe.len())].to_string();
            match next(6) {
                0 => {
                    let had = model.contains(&k);
                    assert_eq!(o.remove(&k), had, "{what}");
                    model.retain(|m| *m != k);
                }
                1 => {
                    o.insert_among(k.clone(), siblings, by_name);
                    if !model.contains(&k) {
                        model.push(k.clone());
                    }
                }
                2 => {
                    let gone: Vec<String> = (0..next(3))
                        .map(|_| universe[next(universe.len())].to_string())
                        .collect();
                    let add: Vec<String> = (0..next(4))
                        .map(|_| universe[next(universe.len())].to_string())
                        .collect();
                    o.apply(gone.clone(), add.clone(), siblings, by_name);
                    model.retain(|m| !gone.contains(m));
                    for a in add {
                        if !model.contains(&a) {
                            model.push(a);
                        }
                    }
                }
                3 => {
                    let to = universe[next(universe.len())].to_string();
                    let from = k.clone();
                    o.rekey_with(|x| (*x == from).then(|| to.clone()));
                    let mut seen = std::collections::HashSet::new();
                    model = model
                        .into_iter()
                        .map(|m| if m == from { to.clone() } else { m })
                        .filter(|m| seen.insert(m.clone()))
                        .collect();
                }
                4 => {
                    let (from, to) = (k.clone(), universe[next(universe.len())].to_string());
                    o.rekey_with(moved(&from, &to));
                    let mut seen = std::collections::HashSet::new();
                    let f = moved(&from, &to);
                    model = model
                        .into_iter()
                        .map(|m| f(&m).unwrap_or(m))
                        .filter(|m| seen.insert(m.clone()))
                        .collect();
                }
                _ => {
                    o.resort(by_name);
                    model.sort_by(by_name);
                }
            }
            consistent(&o, &what);
            let mut a = o.keys.clone();
            let mut b = model.clone();
            a.sort();
            b.sort();
            assert_eq!(a, b, "{what}: same set of keys");
            for key in universe {
                assert_eq!(
                    o.contains(&key.to_string()),
                    model.contains(&key.to_string()),
                    "{what}"
                );
            }
        }
    }
}
