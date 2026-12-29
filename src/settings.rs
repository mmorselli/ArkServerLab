//! Only configuration keys and non-sensitive numeric/boolean values are reported.
use crate::read::wide;
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{fs, path::Path};

#[derive(Serialize, Debug)]
pub struct Setting {
    pub file: String,
    pub line: usize,
    pub section: String,
    pub key: String,
    pub value: String,
}

fn display(key: &str, text: &str) -> String {
    let key = key.to_ascii_lowercase();
    let sensitive = [
        "pass",
        "secret",
        "token",
        "key",
        "user",
        "admin",
        "session",
        "address",
        "auth",
        "webhook",
        "login",
        "steamid",
        "rcon",
        "commandline",
        "port",
        "clusterid",
    ];
    if !sensitive.iter().any(|k| key.contains(k))
        && (text.eq_ignore_ascii_case("true")
            || text.eq_ignore_ascii_case("false")
            || (text.len() <= 24 && text.parse::<f64>().is_ok_and(f64::is_finite)))
    {
        text.to_owned()
    } else {
        "<redacted>".to_owned()
    }
}

fn parse(file: &str, content: &str, needle: &str) -> Vec<Setting> {
    let mut section = "";
    let mut found = Vec::new();
    for (i, row) in content.lines().enumerate() {
        let line = row.trim();
        if let Some(s) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            section = s;
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.starts_with([';', '#', '/']) || !key.to_ascii_lowercase().contains(needle) {
            continue;
        }
        found.push(Setting {
            file: file.to_string(),
            line: i + 1,
            section: section.to_string(),
            key: key.to_string(),
            value: display(key, value.trim()),
        });
    }
    found
}

pub fn search(root: &Path, query: &str) -> Result<(Vec<String>, Vec<Setting>)> {
    let mut files = vec![];
    let mut matches = vec![];
    for dir in [
        "ShooterGame/Saved/Config/WindowsServer",
        "ShooterGame/Config",
    ] {
        let folder = root.join(dir);
        if !folder.is_dir() {
            continue;
        }
        for entry in fs::read_dir(&folder)? {
            let entry = entry?;
            let path = entry.path();
            if !entry.file_type()?.is_file()
                || !path
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("ini"))
            {
                continue;
            }
            ensure!(
                entry.metadata()?.len() < 32 * 1024 * 1024,
                "INI file too large: {}",
                path.display()
            );
            let bytes = fs::read(&path).with_context(|| path.display().to_string())?;
            let text = if bytes.starts_with(&[255, 254]) {
                wide(&bytes[2..])?
            } else {
                String::from_utf8_lossy(&bytes)
                    .trim_start_matches('\u{feff}')
                    .to_owned()
            };
            let file = format!("{dir}/{}", entry.file_name().to_string_lossy());
            matches.extend(parse(&file, &text, &query.to_ascii_lowercase()));
            files.push(file);
        }
    }
    files.sort();
    matches.sort_by_key(|s| (s.file.clone(), s.line));
    Ok((files, matches))
}

#[cfg(test)]
mod tests {
    #[test]
    fn settings_do_not_reveal_passwords() {
        let rows = super::parse(
            "test.ini",
            "[ServerSettings]\n;Demo=false\nDemo=1.66\nServerPassword=123456\nName=Private\nDemo=true",
            "",
        );
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].value, "1.66");
        assert_eq!(rows[1].value, "<redacted>");
        assert_eq!(rows[2].value, "<redacted>");
        assert_eq!(rows[3].line, 6);
    }
}
