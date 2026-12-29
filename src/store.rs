//! WindowsServer IoStore v8. Directory paths are identifiers, never output paths.
use crate::read::*;
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

const NONE: usize = u32::MAX as usize;
const MAX_PACKAGE: usize = 128 * 1024 * 1024;

#[derive(Debug, Serialize)]
pub struct Asset {
    pub path: String,
    pub container: String,
    pub index: usize,
    pub bytes: usize,
}

struct Toc {
    name: String,
    data: Vec<u8>,
    entries: usize,
    offsets: usize,
    blocks: usize,
    block_count: usize,
    block_size: usize,
    codecs: Vec<String>,
    directory: std::ops::Range<usize>,
    ucas: PathBuf,
}

fn number(bytes: &[u8]) -> usize {
    bytes.iter().fold(0, |n, b| (n << 8) | *b as usize)
}
fn little(bytes: &[u8]) -> usize {
    bytes.iter().rev().fold(0, |n, b| (n << 8) | *b as usize)
}

impl Toc {
    fn open(path: &Path) -> Result<Self> {
        ensure!(
            fs::metadata(path)?.len() <= 256 * 1024 * 1024,
            "index file too large"
        );
        let data = fs::read(path)?;
        let b = &data;
        ensure!(
            b.len() >= 144 && &b[..16] == b"-==--==--==--==-",
            "invalid IoStore signature"
        );
        ensure!(b[16] == 8, "unsupported IoStore version {}", b[16]);
        ensure!(
            b[80] & 6 == 0,
            "encrypted or signed containers are unsupported"
        );
        ensure!(
            index(b, 52)? == 1,
            "multi-partition containers are unsupported"
        );
        let entries = index(b, 24)?;
        let block_count = index(b, 28)?;
        let block_size = index(b, 44)?;
        ensure!(
            index(b, 32)? == 12 && (1..=16_777_216).contains(&block_size),
            "unsupported block layout"
        );
        let offsets = index(b, 20)? + entries * 12;
        let blocks = offsets + entries * 10 + 4 * (index(b, 84)? + index(b, 96)?);
        let mut r = Reader {
            b,
            pos: blocks + block_count * 12,
        };
        let mut codecs = vec!["None".to_owned()];
        let width = index(b, 40)?;
        ensure!(index(b, 36)? <= 255 && width <= 4096, "invalid codec table");
        for _ in 0..index(b, 36)? {
            codecs.push(
                std::str::from_utf8(r.take(width)?)?
                    .trim_end_matches('\0')
                    .to_string(),
            );
        }
        let start = r.pos;
        r.take(index(b, 48)?)?;
        let directory = start..r.pos;
        Ok(Self {
            name: path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string(),
            data,
            entries,
            offsets,
            blocks,
            block_count,
            block_size,
            codecs,
            directory,
            ucas: path.with_extension("ucas"),
        })
    }

    fn extent(&self, id: usize) -> Result<(usize, usize)> {
        ensure!(id < self.entries, "chunk index out of bounds");
        let pair = slice(&self.data, self.offsets + id * 10, 10)?;
        Ok((number(&pair[..5]), number(&pair[5..])))
    }

    fn list(&self) -> Result<Vec<Asset>> {
        let mut r = Reader::new(&self.data[self.directory.clone()]);
        let mount = r
            .string()?
            .trim_start_matches("../")
            .trim_end_matches('/')
            .to_owned();
        let dirs = r.u32()? as usize;
        let dir = r.take(dirs * 16)?;
        let files = r.u32()? as usize;
        let file = r.take(files * 12)?;
        let count = r.u32()? as usize;
        ensure!(
            count <= 2_000_000 && files <= 2_000_000 && dirs <= 2_000_000,
            "directory index too large"
        );
        let names = (0..count).map(|_| r.string()).collect::<Result<Vec<_>>>()?;
        let name = |id: usize| names.get(id).context("missing directory or file name");
        let mut seen_dirs = vec![false; dirs];
        let mut seen_files = vec![false; files];
        let mut todo = vec![(0usize, mount)];
        let mut out = Vec::new();
        while let Some((id, parent)) = todo.pop() {
            ensure!(
                id < dirs && !seen_dirs[id],
                "directory cycle or invalid directory"
            );
            seen_dirs[id] = true;
            let it = &dir[id * 16..];
            let sub = index(it, 4)?;
            let sib = index(it, 8)?;
            if sib != NONE {
                todo.push((sib, parent.clone()));
            }
            let mut here = parent;
            let key = index(it, 0)?;
            if key != NONE {
                if !here.is_empty() {
                    here.push('/');
                }
                here.push_str(name(key)?);
            }
            ensure!(here.len() < 8192, "path too long");
            if sub != NONE {
                todo.push((sub, here.clone()));
            }
            let mut pos = index(it, 12)?;
            while pos != NONE {
                ensure!(
                    pos < files && !seen_files[pos],
                    "file list cycle or invalid file"
                );
                seen_files[pos] = true;
                let entry = &file[pos * 12..];
                let leaf = name(index(entry, 0)?)?;
                let key = index(entry, 8)?;
                if leaf.ends_with(".uasset") || leaf.ends_with(".umap") {
                    let path = format!("{here}/{leaf}").replace("ShooterGame/Content/", "/Game/");
                    out.push(Asset {
                        path,
                        container: self.name.clone(),
                        index: key,
                        bytes: self.extent(key)?.1,
                    });
                }
                pos = index(entry, 4)?;
            }
        }
        ensure!(seen_files.iter().all(|v| *v), "incomplete directory");
        Ok(out)
    }

    fn read(&self, id: usize) -> Result<Vec<u8>> {
        let (offset, len) = self.extent(id)?;
        ensure!(
            (1..=MAX_PACKAGE).contains(&len),
            "invalid package size {len} (max 128 MiB)"
        );
        let mut input = File::open(&self.ucas).with_context(|| self.ucas.display().to_string())?;
        let mut out = Vec::with_capacity(len);
        let mut decoder = oozextract::Extractor::new();
        for j in offset / self.block_size..(offset + len).div_ceil(self.block_size) {
            ensure!(j < self.block_count, "IoStore block index out of bounds");
            let h = slice(&self.data, self.blocks + j * 12, 12)?;
            let (start, packed, size) = (little(&h[..5]), little(&h[5..8]), little(&h[8..11]));
            ensure!(
                packed > 0 && packed <= 2 * self.block_size && size <= self.block_size,
                "invalid block"
            );
            let mut src = vec![0; packed];
            input.seek(SeekFrom::Start(start as u64))?;
            input.read_exact(&mut src)?;
            let bytes = match self
                .codecs
                .get(h[11] as usize)
                .context("codec not found")?
                .as_str()
            {
                "None" if size == packed => src,
                "Oodle" => {
                    let mut buf = vec![0; size];
                    let written = decoder
                        .read_from_slice(&src, &mut buf)
                        .map_err(|e| anyhow::anyhow!("Oodle block {j}: {e}"))?;
                    ensure!(written == size, "incomplete Oodle block");
                    buf
                }
                other => bail!("unsupported codec: {other}"),
            };
            let lo = offset.saturating_sub(j * self.block_size);
            let hi = size.min(offset + len - j * self.block_size);
            out.extend_from_slice(bytes.get(lo..hi).context("invalid UCAS range")?);
        }
        ensure!(out.len() == len, "incomplete package");
        Ok(out)
    }
}

pub struct Store {
    tocs: Vec<Toc>,
    pub assets: Vec<Asset>,
    pub warnings: Vec<String>,
    pub root: PathBuf,
}

impl Store {
    pub fn open(root: PathBuf) -> Result<Self> {
        let dir = root.join("ShooterGame/Content/Paks");
        let mut paths = Vec::new();
        for entry in fs::read_dir(&dir).with_context(|| dir.display().to_string())? {
            let path = entry?.path();
            if path.extension().is_some_and(|s| s == "utoc")
                && path.file_stem().is_some_and(|s| s != "global")
            {
                paths.push(path);
            }
        }
        paths.sort();
        let mut store = Self {
            root,
            assets: vec![],
            warnings: vec![],
            tocs: vec![],
        };
        for path in paths {
            let result = Toc::open(&path).and_then(|toc| Ok((toc.list()?, toc)));
            match result {
                Ok((assets, toc)) => {
                    store.tocs.push(toc);
                    store.assets.extend(assets);
                }
                Err(e) => store.warnings.push(format!("{}: {e:#}", path.display())),
            }
        }
        ensure!(
            !store.assets.is_empty(),
            "no readable packages in {}. {}",
            dir.display(),
            store.warnings.join(", ")
        );
        Ok(store)
    }

    pub fn lookup(&self, query: &str, container: Option<&str>) -> Result<&Asset> {
        let matches: Vec<_> = self
            .assets
            .iter()
            .filter(|a| {
                let stem = a.path.rsplit_once('.').map_or(a.path.as_str(), |v| v.0);
                let leaf = stem.rsplit('/').next().unwrap_or(stem);
                let filename = a.path.rsplit('/').next().unwrap_or(&a.path);
                container.is_none_or(|c| a.container.eq_ignore_ascii_case(c))
                    && [&a.path, stem, leaf, filename]
                        .iter()
                        .any(|name| name.eq_ignore_ascii_case(query))
            })
            .collect();
        match matches.as_slice() {
            [asset] => Ok(asset),
            [] => bail!("package '{query}' not found. Use find with part of the name"),
            _ => bail!(
                "ambiguous name. Use the full path and --container. {}",
                matches
                    .iter()
                    .take(6)
                    .map(|a| format!("{} [{}]", a.path, a.container))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }

    pub fn read(&self, asset: &Asset) -> Result<Vec<u8>> {
        self.tocs
            .iter()
            .find(|t| t.name == asset.container)
            .context("missing container")?
            .read(asset.index)
    }

    pub fn global(&self) -> Result<Vec<u8>> {
        let path = self.root.join("ShooterGame/Content/Paks/global.utoc");
        let toc = Toc::open(&path)?;
        ensure!(
            toc.entries == 1,
            "global.utoc with multiple logical chunks is unsupported"
        );
        toc.read(0)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn endian() {
        assert_eq!(super::number(&[1, 2, 3, 4, 5]), 0x0102030405);
        assert_eq!(super::little(&[1, 2, 3, 4, 5]), 0x0504030201);
    }
}
