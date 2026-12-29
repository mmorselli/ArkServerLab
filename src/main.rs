mod compare;
mod defaults;
mod kismet;
mod read;
mod settings;
mod store;
mod zen;

use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use serde_json::{Value, json};
use std::{
    fmt::Write as _,
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
};
use store::{Asset, Store};
use zen::{Globals, Package};

#[derive(Parser)]
#[command(
    version,
    about = "ArkServerLab | Read-only analysis of ARK Survival Ascended server Blueprints",
    after_help = "Examples:\n  arklab find Gacha_Character\n  arklab code Gacha_Character_BP InitializeProduction --filter 0.99 -C 2\n  arklab settings ElementalIsland --asset DT_DayCycle"
)]
struct Cli {
    /// Server root containing ShooterGame. Defaults to the project's arkserver directory.
    #[arg(long, global = true, env = "ARK_SERVER_DIR", value_name = "DIRECTORY")]
    server: Option<PathBuf>,
    /// Exact container name to resolve duplicate asset names.
    #[arg(long, global = true)]
    container: Option<String>,
    /// Write structured results to stdout and errors to stderr.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    cmd: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Search package paths without decompressing packages.
    Find {
        query: String,
        /// Maximum number of results. Use 0 for all results.
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },
    /// List functions, exports, names or imports.
    Inspect {
        asset: String,
        #[arg(long, value_enum, default_value = "functions")]
        list: List,
        #[arg(long, default_value = "")]
        filter: String,
    },
    /// Read serialized values from the class default object or a named export.
    Defaults {
        asset: String,
        #[arg(long)]
        export: Option<String>,
        #[arg(long, default_value = "")]
        filter: String,
    },
    /// Disassemble a function into pseudocode with VM labels.
    Code {
        asset: String,
        function: String,
        /// Filter by text, VM label or native call.
        #[arg(long, default_value = "")]
        filter: String,
        /// Number of instructions to show before and after each match.
        #[arg(short = 'C', long, default_value_t = 0)]
        context: usize,
        /// Include nested expression opcodes and call names.
        #[arg(long)]
        ops: bool,
    },
    /// Search names, imports, defaults and instructions across a package.
    Refs { asset: String, term: String },
    /// Find local INI keys. Use --asset to search a Blueprint as well.
    Settings {
        term: String,
        #[arg(long)]
        asset: Option<String>,
    },
    /// Compare packages with a saved JSON check report without changing it.
    Compare {
        /// UTF-8 file produced by arklab --json check.
        baseline: PathBuf,
    },
    /// Check decoding coverage, lengths and references after an update.
    Check {
        /// Exact asset names. Defaults to Gacha_Character_BP and DT_DayCycle.
        assets: Vec<String>,
    },
}
#[derive(clap::ValueEnum, Clone, Copy)]
enum List {
    Functions,
    Exports,
    Names,
    Imports,
}

fn server_root(explicit: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(path) = explicit {
        return path
            .canonicalize()
            .with_context(|| path.display().to_string());
    }
    let exe = std::env::current_exe()?;
    for parent in exe.ancestors().skip(1).take(5) {
        let path = parent.join("arkserver");
        if path.join("ShooterGame/Content/Paks").is_dir() {
            return Ok(path);
        }
    }
    anyhow::bail!(
        "server not found. Install the server in arkserver or use --server <directory containing ShooterGame>"
    )
}

fn matches(text: &str, term: &str) -> bool {
    text.to_ascii_lowercase()
        .contains(&term.to_ascii_lowercase())
}

#[derive(Default)]
struct Report {
    text: String,
    data: serde_json::Map<String, Value>,
    issues: Vec<String>,
}

impl Report {
    fn insert(&mut self, key: &str, val: impl serde::Serialize) {
        self.data.insert(key.to_owned(), json!(val));
    }
    fn header(&mut self, asset: &Asset, p: &Package) -> Result<()> {
        writeln!(
            self.text,
            "{}  [{} #{}]  {} bytes\nBLAKE3 {}",
            asset.path, asset.container, asset.index, asset.bytes, p.hash
        )?;
        self.insert("asset", asset);
        self.insert("blake3", &p.hash);
        Ok(())
    }
    fn inspect(&mut self, p: &Package, list: List, term: &str) -> Result<()> {
        match list {
            List::Functions | List::Exports => {
                let mut entries = vec![];
                for item in &p.exports {
                    if matches!(list, List::Functions) && item.class != "Function" {
                        continue;
                    }
                    if !matches(&item.name, term) {
                        continue;
                    }
                    writeln!(
                        self.text,
                        "#{:<5} 0x{:08X} {:>9} B  {}  [{}]",
                        item.id, item.offset, item.size, item.name, item.class
                    )?;
                    if item.parent != "None" {
                        writeln!(self.text, "    parent: {}", item.parent)?;
                    }
                    entries.push(item);
                }
                if entries.is_empty() {
                    writeln!(
                        self.text,
                        "No matching exports. Use --list exports to check the parent class."
                    )?;
                }
                self.insert("exports", entries);
            }
            List::Names | List::Imports => {
                let is_import = matches!(list, List::Imports);
                let items = if is_import { &p.imports } else { &p.names };
                let mut rows = vec![];
                for (i, s) in items
                    .iter()
                    .enumerate()
                    .filter(|(_, name)| matches(name, term))
                {
                    let id = if is_import { -(i as i64) - 1 } else { i as i64 };
                    writeln!(self.text, "{id:6}  {s}")?;
                    rows.push(json!({"index":id,"name":s}));
                }
                self.insert(if is_import { "imports" } else { "names" }, rows);
            }
        }
        Ok(())
    }

    fn defaults(&mut self, p: &Package, export: Option<&str>, filter: &str) -> Result<()> {
        let mut dc = defaults::read(p, export)?;
        if let Some(e) = &dc.issue {
            self.issues.push(e.clone());
        }
        dc.properties
            .retain(|v| matches(&v.name, filter) || matches(&v.value.to_string(), filter));
        writeln!(
            self.text,
            "{}  |  {} properties",
            dc.export,
            dc.properties.len()
        )?;
        for prop in &dc.properties {
            let v = if prop.value.is_array() || prop.value.is_object() {
                serde_json::to_string_pretty(&prop.value)?
            } else {
                prop.value.to_string()
            };
            writeln!(
                self.text,
                "+{:06X}  {} [{}] = {v}",
                prop.offset, prop.name, prop.kind
            )?;
        }
        self.insert("defaults", dc);
        Ok(())
    }
    fn code(
        &mut self,
        p: &Package,
        name: &str,
        filter: &str,
        context: usize,
        ops: bool,
    ) -> Result<()> {
        let function = p.function(name)?;
        let mut sc = kismet::decode(p, function)?;
        if let Some(e) = &sc.issue {
            self.issues.push(e.clone());
        }
        let mut show = vec![false; sc.instructions.len()];
        for (i, item) in sc.instructions.iter().enumerate() {
            if item.contains(filter) {
                let end = show.len().min(i.saturating_add(context).saturating_add(1));
                show[i.saturating_sub(context)..end].fill(true);
            }
        }
        writeln!(
            self.text,
            "{}  |  export #{} @ package+0x{:X}  |  {} instructions  |  {} VM bytes",
            name,
            function.id,
            function.offset,
            show.len(),
            sc.vm_bytes
        )?;
        writeln!(self.text, "VM      export+   op   pseudocode")?;
        let mut hidden = false;
        for (inst, show) in sc.instructions.iter_mut().zip(&show) {
            if !show {
                hidden = true;
                continue;
            }
            if hidden {
                writeln!(self.text, "  ...")?;
                hidden = false;
            }
            writeln!(
                self.text,
                "L{:04X}   {:06X}    {}   {}",
                inst.vm, inst.offset, inst.op, inst.pseudo
            )?;
            if ops {
                writeln!(
                    self.text,
                    "                          {}  {}",
                    inst.tokens,
                    inst.calls.join(", ")
                )?;
            } else {
                inst.tokens.clear();
            }
        }
        if hidden {
            writeln!(self.text, "  ...")?;
        }
        let mut keep = show.into_iter();
        sc.instructions.retain(|_| keep.next().unwrap_or(false));
        self.insert("export", function);
        self.insert("script", sc);
        Ok(())
    }

    fn refs(&mut self, p: &Package, term: &str) -> Result<()> {
        self.inspect(p, List::Names, term)?;
        self.inspect(p, List::Imports, term)?;
        if p.exports.iter().any(|e| e.name.starts_with("Default__"))
            && let Err(e) = self.defaults(p, None, term)
        {
            self.issues.push(e.to_string());
        }
        let mut rows = vec![];
        for f in p.functions() {
            if matches(&f.name, term) {
                writeln!(self.text, "def {} #{}", f.name, f.id)?;
            }
            match kismet::decode(p, f) {
                Ok(sc) => {
                    if let Some(e) = sc.issue {
                        self.issues.push(format!("{}: {e}", f.name));
                    }
                    for inst in sc.instructions.iter().filter(|i| i.contains(term)) {
                        writeln!(
                            self.text,
                            "{} L{:04X} +{:06X}  {}",
                            f.name, inst.vm, inst.offset, inst.pseudo
                        )?;
                        rows.push(json!({"function":f.name,"export":f.id,"vm":inst.vm,"offset":inst.offset,"pseudo":inst.pseudo,"calls":inst.calls}));
                    }
                }
                Err(e) => self.issues.push(format!("{}: {e}", f.name)),
            }
        }
        writeln!(
            self.text,
            "{} matching instructions across {} functions",
            rows.len(),
            p.functions().count()
        )?;
        self.insert("references", rows);
        Ok(())
    }

    fn check(&mut self, asset: &Asset, p: &Package) -> Result<Value> {
        let mut functions = 0;
        let mut complete = 0;
        for f in p.functions() {
            functions += 1;
            let issue = match kismet::decode(p, f) {
                Ok(sc) => sc.issue,
                Err(e) => Some(e.to_string()),
            };
            if let Some(e) = issue {
                self.issues
                    .push(format!("{} / {}: {e}", asset.path, f.name));
            } else {
                complete += 1;
            }
        }
        let mut properties = 0;
        let mut unknown = 0;
        match defaults::read(p, None) {
            Ok(dc) => {
                properties = dc.properties.len();
                unknown = dc
                    .properties
                    .iter()
                    .filter(|prop| prop.value.to_string().contains("\"undecoded\""))
                    .count();
                if let Some(e) = dc.issue {
                    self.issues.push(format!("{}: {e}", asset.path));
                }
            }
            Err(e) => self.issues.push(format!("{}: {e}", asset.path)),
        }
        writeln!(
            self.text,
            "{}\n  Kismet {complete}/{functions}  |  properties {properties}, including {unknown} with opaque data\n  BLAKE3 {}",
            asset.path, p.hash
        )?;
        Ok(
            json!({"asset":asset,"blake3":p.hash,"functions":functions,"decoded":complete,"properties":properties,"opaque_properties":unknown}),
        )
    }
}

fn run(cli: &Cli) -> Result<Report> {
    use Command::*;
    let root = server_root(cli.server.clone())?;
    let mut report = Report::default();
    report.insert("version", env!("CARGO_PKG_VERSION"));
    report.insert("server", &root);
    if let Settings { term, asset } = &cli.cmd {
        ensure!(!term.trim().is_empty(), "enter part of a setting name");
        let (files, hits) = settings::search(&root, term)?;
        writeln!(
            report.text,
            "{} INI files searched, {} matches",
            files.len(),
            hits.len()
        )?;
        for s in &hits {
            writeln!(
                report.text,
                "{}:{} [{}] {} = {}",
                s.file, s.line, s.section, s.key, s.value
            )?;
        }
        report.insert("files", files);
        report.insert("settings", hits);
        if asset.is_none() {
            return Ok(report);
        }
    }
    let store = Store::open(root)?;
    report.issues.extend(store.warnings.iter().cloned());
    report.insert("catalog_count", store.assets.len());
    let container = cli.container.as_deref();
    if let Find { query, limit } = &cli.cmd {
        let mut results: Vec<_> = store
            .assets
            .iter()
            .filter(|a| {
                container.is_none_or(|c| a.container.eq_ignore_ascii_case(c))
                    && matches(&a.path, query)
            })
            .collect();
        results.sort_by_key(|a| &a.path);
        let count = results.len();
        if *limit != 0 {
            results.truncate(*limit);
        }
        writeln!(
            report.text,
            "{} packages indexed, {count} matches, {} shown",
            store.assets.len(),
            results.len()
        )?;
        for item in &results {
            writeln!(
                report.text,
                "{}  [{} #{}]  {} B",
                item.path, item.container, item.index, item.bytes
            )?;
        }
        report.insert("match_count", count);
        report.insert("assets", results);
        return Ok(report);
    }
    if let Compare { baseline } = &cli.cmd {
        compare::run(&mut report, &store, baseline, container)?;
        return Ok(report);
    }
    let globals = Globals::parse(&store.global()?).context("reading global symbols")?;
    let load = |a: &Asset| Package::parse(store.read(a)?, &globals).with_context(|| a.path.clone());
    if let Check { assets } = &cli.cmd {
        let builtin = vec!["Gacha_Character_BP".to_owned(), "DT_DayCycle".to_owned()];
        let list = if assets.is_empty() { &builtin } else { assets };
        let mut checks = vec![];
        writeln!(report.text, "{} packages indexed", store.assets.len())?;
        for name in list {
            let item = store.lookup(name, container)?;
            let p = load(item)?;
            checks.push(report.check(item, &p)?);
        }
        report.insert("checks", checks);
        return Ok(report);
    }
    let asset = match &cli.cmd {
        Inspect { asset, .. }
        | Code { asset, .. }
        | Defaults { asset, .. }
        | Refs { asset, .. }
        | Settings {
            asset: Some(asset), ..
        } => store.lookup(asset, container)?,
        _ => unreachable!(),
    };
    let p = load(asset)?;
    report.header(asset, &p)?;
    match &cli.cmd {
        Inspect { list, filter, .. } => report.inspect(&p, *list, filter)?,
        Defaults { export, filter, .. } => report.defaults(&p, export.as_deref(), filter)?,
        Code {
            function,
            filter,
            context,
            ops,
            ..
        } => report.code(&p, function, filter, *context, *ops)?,
        Refs { term, .. } | Settings { term, .. } => report.refs(&p, term)?,
        _ => unreachable!(),
    }
    Ok(report)
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(&cli) {
        Ok(mut r) => {
            let partial = !r.issues.is_empty();
            let text = if cli.json {
                r.data.insert("issues".into(), json!(r.issues));
                Value::Object(r.data).to_string()
            } else {
                for issue in &r.issues {
                    eprintln!("Warning: {issue}");
                }
                r.text
            };
            if let Err(e) = writeln!(io::stdout().lock(), "{}", text.trim_end())
                && e.kind() != io::ErrorKind::BrokenPipe
            {
                eprintln!("{e}");
                return ExitCode::FAILURE;
            }
            if partial {
                ExitCode::from(3)
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(e) => {
            eprintln!("Error: {e:#}");
            ExitCode::FAILURE
        }
    }
}
