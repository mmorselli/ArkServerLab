use crate::read::*;
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::collections::HashMap;

pub struct Globals(HashMap<u64, String>);
impl Globals {
    pub fn parse(b: &[u8]) -> Result<Self> {
        let mut r = Reader::new(b);
        let names = name_batch(&mut r)?;
        let count = r.u32()? as usize;
        let mut symbols = HashMap::new();
        for row in r.take(count * 32)?.as_chunks::<32>().0 {
            let idx = index(row, 0)? & 0x3fff_ffff;
            let name = names
                .get(idx)
                .context("global symbol index out of bounds")?;
            symbols.insert(u64::from_le_bytes(row[8..16].try_into()?), name.clone());
        }
        Ok(Self(symbols))
    }
}

#[derive(Serialize, Debug)]
pub struct Export {
    pub id: usize,
    pub name: String,
    pub offset: usize,
    pub size: usize,
    pub class: String,
    pub parent: String,
}

pub struct Package {
    pub data: Vec<u8>,
    pub names: Vec<String>,
    pub imports: Vec<String>,
    pub exports: Vec<Export>,
    pub hash: String,
    pub unversioned: bool,
}

fn numbered(name: &str, num: u32) -> String {
    if num == 0 {
        name.to_string()
    } else {
        format!("{name}_{}", num - 1)
    }
}

impl Package {
    pub fn parse(data: Vec<u8>, global: &Globals) -> Result<Self> {
        let b = &data;
        ensure!(
            index(b, 0)? == 0,
            "explicitly versioned Zen packages are unsupported"
        );
        let header = index(b, 4)?;
        let imp = index(b, 28)?;
        let exp = index(b, 32)?;
        let bundle = index(b, 36)?;
        let packages = index(b, 48)?;
        ensure!(
            60 <= imp
                && imp <= exp
                && exp <= bundle
                && bundle <= packages
                && packages <= header
                && header <= b.len(),
            "unrecognized Zen header"
        );
        ensure!(
            (exp - imp).is_multiple_of(8) && (bundle - exp).is_multiple_of(72),
            "unsupported Zen map sizes"
        );
        let names = name_batch(&mut Reader::new(&b[60..imp]))?;
        let deps = if packages < header {
            name_batch(&mut Reader::new(&b[packages..header]))?
        } else {
            vec![]
        };
        let resolve = |val: u64| -> String {
            match val >> 62 {
                1 => global
                    .0
                    .get(&val)
                    .cloned()
                    .unwrap_or_else(|| format!("script#{val:016x}")),
                2 => deps
                    .get(((val >> 32) & 0x3fff_ffff) as usize)
                    .cloned()
                    .unwrap_or_else(|| format!("import#{val:016x}")),
                0 => format!("export#{}", val),
                _ => "None".into(),
            }
        };
        let imports = b[imp..exp]
            .as_chunks::<8>()
            .0
            .iter()
            .map(|p| resolve(u64::from_le_bytes(*p)))
            .collect();
        let mut exports = vec![];
        for (id, it) in b[exp..bundle].as_chunks::<72>().0.iter().enumerate() {
            let mut r = Reader::new(it);
            let offset = header
                .checked_add(r.u64()? as usize)
                .context("invalid export offset")?;
            let size = r.u64()? as usize;
            slice(b, offset, size)?;
            let name = names
                .get((r.u32()? & 0x3fff_ffff) as usize)
                .context("export name index out of bounds")?;
            let name = numbered(name, r.u32()?);
            r.u64()?; // outer
            let class = resolve(r.u64()?);
            let parent = resolve(r.u64()?);
            exports.push(Export {
                id,
                name,
                offset,
                size,
                class,
                parent,
            });
        }
        let hash = blake3::hash(b).to_hex().to_string();
        let unversioned = u32_at(b, 16)? & 0x2000 != 0;
        Ok(Self {
            data,
            names,
            imports,
            exports,
            hash,
            unversioned,
        })
    }
    pub fn body(&self, e: &Export) -> &[u8] {
        &self.data[e.offset..e.offset + e.size]
    }
    pub fn name(&self, r: &mut Reader<'_>) -> Result<String> {
        let idx = r.u32()? as usize;
        let s = self
            .names
            .get(idx)
            .with_context(|| format!("invalid FName #{idx}"))?;
        Ok(numbered(s, r.u32()?))
    }
    pub fn object(&self, id: i32) -> Result<String> {
        match id.cmp(&0) {
            std::cmp::Ordering::Equal => Ok("None".into()),
            std::cmp::Ordering::Greater => Ok(self
                .exports
                .get(id as usize - 1)
                .context("invalid export")?
                .name
                .clone()),
            std::cmp::Ordering::Less => Ok(self
                .imports
                .get(id.unsigned_abs() as usize - 1)
                .context("invalid import")?
                .clone()),
        }
    }
    pub fn functions(&self) -> impl Iterator<Item = &Export> {
        self.exports.iter().filter(|e| e.class == "Function")
    }
    pub fn function(&self, name: &str) -> Result<&Export> {
        let mut matches = self
            .functions()
            .filter(|e| e.name.eq_ignore_ascii_case(name));
        let item = matches
            .next()
            .with_context(|| format!("function '{name}' not found"))?;
        ensure!(matches.next().is_none(), "ambiguous function name: {name}");
        Ok(item)
    }
}
