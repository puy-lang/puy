//! Runs the cases of the YAML test suite against puy-yaml.
//!
//! The suite is not in the repository (docs/rights.md, chapter 6): `scripts/yaml-suite.py`
//! downloads a pinned release, checks its hash and runs this test with its directory in
//! `PUY_YAML_TEST_SUITE`. Without the variable the test does nothing. A case is a directory with
//! the input `in.yaml` and either a file `error` or the documents as JSON in `in.json`; a case
//! with neither only has to be read. The cases that are known to differ are listed with a reason
//! in `tests/suite-skip.txt`; a listed case that passes is an error too.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use puy_yaml::{Node, Value, Version, parse_all};

/// The directories with an `in.yaml` under `dir`, by their path in the suite (`229Q`, `VJP3/00`).
fn cases(root: &Path, dir: &Path, found: &mut Vec<(String, PathBuf)>) {
    let entries = std::fs::read_dir(dir).expect("the directory of the suite can be read");
    for entry in entries {
        let path = entry.expect("the entry can be read").path();
        let name = path.strip_prefix(root).expect("the case is in the suite");
        let name = name.to_string_lossy().replace('\\', "/");
        // `name/` and `tags/` hold links to the cases
        if !path.is_dir() || name == "name" || name == "tags" {
            continue;
        }
        if path.join("in.yaml").exists() {
            found.push((name, path));
        } else {
            cases(root, &path, found);
        }
    }
}

fn matches(node: &Node, json: &serde_json::Value) -> bool {
    use serde_json::Value as Json;
    match (&node.value, json) {
        (Value::Null, Json::Null) => true,
        (Value::Boolean(a), Json::Bool(b)) => a == b,
        (Value::Integer(a), Json::Number(b)) => b.as_i64() == Some(*a),
        (Value::Float(a), Json::Number(b)) => b.as_f64() == Some(*a),
        (Value::String(a), Json::String(b)) => **a == **b,
        (Value::Sequence(a), Json::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| matches(a, b))
        }
        (Value::Mapping(a), Json::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, a)| b.get(&**key).is_some_and(|b| matches(a, b)))
        }
        _ => false,
    }
}

/// What is wrong with a case, if anything.
fn run(dir: &Path) -> Result<(), String> {
    let read = |name: &str| std::fs::read_to_string(dir.join(name));
    let source = read("in.yaml").expect("the input is UTF-8");
    let result = parse_all(&source, Version::V1_2);
    if dir.join("error").exists() {
        return match result {
            Err(_) => Ok(()),
            Ok(documents) => Err(format!("expected an error, found {documents:?}")),
        };
    }
    let documents = result.map_err(|e| format!("unexpected error: {e}"))?;
    let Ok(json) = read("in.json") else {
        return Ok(());
    };
    let expected: Vec<serde_json::Value> = serde_json::Deserializer::from_str(&json)
        .into_iter()
        .collect::<Result<_, _>>()
        .expect("the expectation is JSON");
    let same = documents.len() == expected.len()
        && documents.iter().zip(&expected).all(|(a, b)| matches(a, b));
    if same {
        Ok(())
    } else {
        Err(format!("expected {expected:?}, found {documents:?}"))
    }
}

#[test]
fn yaml_test_suite() {
    let Ok(root) = std::env::var("PUY_YAML_TEST_SUITE") else {
        eprintln!("PUY_YAML_TEST_SUITE is not set; run scripts/yaml-suite.py to run the suite");
        return;
    };
    let mut skip: BTreeSet<&str> = include_str!("suite-skip.txt")
        .lines()
        .map(|line| line.split('#').next().unwrap_or("").trim())
        .filter(|name| !name.is_empty())
        .collect();
    let mut found = Vec::new();
    cases(Path::new(&root), Path::new(&root), &mut found);
    found.sort();
    assert!(
        found.len() > 300,
        "the suite has only {} cases",
        found.len()
    );
    let (skipped, mut failed, mut passed_anyway) = (skip.len(), Vec::new(), Vec::new());
    for (name, dir) in &found {
        match (run(dir), skip.remove(&**name)) {
            (Ok(()), false) | (Err(_), true) => {}
            (Ok(()), true) => passed_anyway.push(name),
            (Err(problem), false) => {
                eprintln!("{name}: {problem}");
                failed.push(name);
            }
        }
    }
    eprintln!(
        "{} cases, {} failed, {skipped} skipped",
        found.len(),
        failed.len()
    );
    assert!(failed.is_empty(), "failed cases: {failed:?}");
    assert!(
        passed_anyway.is_empty(),
        "skipped cases that pass: {passed_anyway:?}"
    );
    assert!(skip.is_empty(), "skipped cases that do not exist: {skip:?}");
}
