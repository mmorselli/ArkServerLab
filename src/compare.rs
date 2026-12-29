//! Compare decompressed package bytes by virtual path, even if a patch changes Zen serialization.
use crate::{Report, store::Store};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::json;
use std::{fmt::Write as _, fs, path::Path};

#[derive(Deserialize)]
struct Baseline {
    checks: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    asset: Locator,
    blake3: String,
}

#[derive(Deserialize)]
struct Locator {
    path: String,
}

fn parse(text: &str) -> Result<Baseline> {
    let report: Baseline = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .context("expected a UTF-8 report from arklab --json check")?;
    ensure!(!report.checks.is_empty(), "report contains no packages");
    for row in &report.checks {
        let path = &row.asset.path;
        ensure!(
            path.starts_with('/') && !path.contains(char::is_control),
            "expected the full virtual package path"
        );
        ensure!(
            row.blake3.len() == 64 && row.blake3.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid BLAKE3 hash for {path}"
        );
    }
    Ok(report)
}

pub fn run(report: &mut Report, store: &Store, file: &Path, container: Option<&str>) -> Result<()> {
    let text = fs::read_to_string(file).with_context(|| file.display().to_string())?;
    let baseline = parse(&text)?;
    let mut rows = vec![];
    let (mut same, mut changed, mut unavailable) = (0, 0, 0);
    for entry in baseline.checks {
        let path = entry.asset.path;
        let result = store.lookup(&path, container).and_then(|item| {
            let hash = blake3::hash(&store.read(item)?).to_hex().to_string();
            Ok((item, hash))
        });
        match result {
            Ok((item, hash)) => {
                let equal = hash.eq_ignore_ascii_case(&entry.blake3);
                let (status, label) = if equal {
                    same += 1;
                    ("same", "Unchanged")
                } else {
                    changed += 1;
                    ("changed", "CHANGED")
                };
                writeln!(report.text, "{label:<16} {path}")?;
                if !equal {
                    writeln!(report.text, "  before {}\n  after  {hash}", entry.blake3)?;
                }
                rows.push(
                    json!({"asset":item, "before":entry.blake3, "after":hash, "status":status}),
                );
            }
            Err(err) => {
                unavailable += 1;
                report.issues.push(format!("{path}: {err:#}"));
                writeln!(report.text, "Unavailable      {path}")?;
                rows.push(json!({"asset":{"path":path}, "before":entry.blake3, "after":null, "status":"unavailable"}));
            }
        }
    }
    writeln!(
        report.text,
        "Unchanged {same}  |  changed {changed}  |  unavailable {unavailable}"
    )?;
    report.insert("baseline", file);
    report.insert("comparisons", rows);
    report.insert(
        "summary",
        json!({"same":same,"changed":changed,"unavailable":unavailable}),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_utf8_bom_and_extra_check_fields() {
        let data = json!({"version":"0", "checks":[{"asset":{"path":"/Game/A.uasset","index":42}, "blake3":"0".repeat(64), "decoded":3}]});
        let old = parse(&format!("\u{feff}{data}")).unwrap();
        assert_eq!(old.checks[0].asset.path, "/Game/A.uasset");
    }

    #[test]
    fn rejects_empty_or_incomplete_baseline() {
        assert!(parse(r#"{"checks":[]}"#).is_err());
        assert!(
            parse(r#"{"checks":[{"asset":{"path":"/Game/Foo.uasset"},"blake3":"abc"}]}"#).is_err()
        );
        assert!(parse(r#"{"assets":[]}"#).is_err());
    }
}
