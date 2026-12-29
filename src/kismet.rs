//! Structural disassembly of serialized Kismet, without executing the script.
use crate::{
    read::*,
    zen::{Export, Package},
};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Debug, Serialize)]
pub struct Instruction {
    /// Offset in the export payload, not a physical offset in a UCAS file.
    pub offset: usize,
    pub vm: usize,
    pub op: String,
    pub pseudo: String,
    pub calls: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tokens: String,
}

impl Instruction {
    pub fn contains(&self, term: &str) -> bool {
        crate::matches(&self.pseudo, term)
            || self.calls.iter().any(|s| crate::matches(s, term))
            || crate::matches(&format!("L{:04X}", self.vm), term)
    }
}

#[derive(Serialize)]
pub struct Script {
    pub function: String,
    pub start: usize,
    pub serialized_bytes: usize,
    pub vm_bytes: usize,
    pub instructions: Vec<Instruction>,
    pub issue: Option<String>,
}

// FStruct serializes the VM and disk lengths right before the code. The bytecode
// ends with EX_EndOfScript. Do not guess individual opcodes by searching raw bytes.
fn candidates_for(body: &[u8]) -> Result<Vec<(usize, usize, usize)>> {
    let mut candidates = Vec::new();
    for at in 8..body.len().saturating_sub(3) {
        let n = index(body, at - 4)?;
        let end = at + n;
        if n > 0
            && end <= body.len()
            && body[end - 1] == 0x53
            && (4..=256).contains(&(body.len() - end))
        {
            let vm = index(body, at - 8)?;
            if vm > 0 && vm <= 2 * n {
                candidates.push((at, n, vm));
            }
        }
    }
    ensure!(
        !candidates.is_empty() && candidates.len() <= 16,
        "unrecognized bytecode boundaries"
    );
    Ok(candidates)
}

struct Decoder<'a> {
    pkg: &'a Package,
    r: Reader<'a>,
    delta: isize,
    calls: Vec<String>,
    nodes: usize,
    tokens: String,
}

impl Decoder<'_> {
    fn vm(&self) -> usize {
        self.r.pos.saturating_add_signed(self.delta)
    }
    fn object(&mut self) -> Result<String> {
        self.delta += 4; // FPackageIndex on disk, pointer in memory
        self.pkg.object(self.r.i32()?)
    }
    fn name(&mut self) -> Result<String> {
        self.delta += 4; // FScriptName
        self.pkg.name(&mut self.r)
    }
    fn field(&mut self) -> Result<String> {
        let start = self.r.pos;
        let count = self.r.u32()?;
        ensure!(count <= 64, "property path too long");
        let mut path = Vec::new();
        for _ in 0..count {
            path.push(self.pkg.name(&mut self.r)?);
        }
        self.r.i32()?; // owner
        self.delta += 8 - (self.r.pos - start) as isize;
        path.reverse();
        Ok(path.join("."))
    }
    fn args(&mut self, end: u8, depth: usize) -> Result<Vec<String>> {
        let mut args = Vec::new();
        loop {
            let byte = *self
                .r
                .b
                .get(self.r.pos)
                .context("unterminated argument list")?;
            if byte == end {
                self.r.byte()?;
                break;
            }
            args.push(self.expr(depth + 1)?);
        }
        Ok(args)
    }
    fn string(&mut self, unicode: bool) -> Result<String> {
        let start = self.r.pos;
        let value = if unicode {
            while self.r.u16()? != 0 {}
            wide(&self.r.b[start..self.r.pos - 2])?
        } else {
            while self.r.byte()? != 0 {}
            String::from_utf8_lossy(&self.r.b[start..self.r.pos - 1]).to_string()
        };
        Ok(format!("{value:?}"))
    }

    fn expr(&mut self, depth: usize) -> Result<String> {
        self.nodes += 1;
        ensure!(
            depth < 96 && self.nodes <= 200_000,
            "Kismet complexity limit exceeded"
        );
        let at = self.r.pos;
        let token = self.r.byte()?;
        use std::fmt::Write;
        write!(self.tokens, "{token:02X} ")?;
        let d = depth + 1;
        Ok(match token {
            0x00 | 0x01 | 0x02 | 0x48 | 0x6c => {
                let field = self.field()?;
                let prefix = match token {
                    1 => "self.",
                    2 => "default.",
                    0x48 => "out.",
                    0x6c => "class.",
                    _ => "",
                };
                format!("{prefix}{field}")
            }
            0x04 => format!("return {}", self.expr(d)?).trim_end().to_owned(),
            0x06 => format!("goto L{:04X}", self.r.u32()?),
            0x07 => {
                let target = self.r.u32()?;
                format!("if !({}) goto L{target:04X}", self.expr(d)?)
            }
            0x09 => {
                self.r.take(3)?;
                format!("assert({})", self.expr(d)?)
            }
            0x0b => String::new(),
            0x0c => format!("nop({})", self.r.i32()?),
            0x0f | 0x14 | 0x43 | 0x44 | 0x5f | 0x60 => {
                if token == 0x0f {
                    self.field()?;
                }
                let lhs = self.expr(d)?;
                let rhs = self.expr(d)?;
                format!("{lhs} = {rhs}")
            }
            0x12 | 0x19 | 0x1a => {
                let receiver = self.expr(d)?;
                self.r.u32()?;
                self.field()?;
                let inner = self.expr(d)?;
                let member = inner.strip_prefix("self.").unwrap_or(&inner);
                let op = if token == 0x1a { "?." } else { "." };
                format!("{receiver}{op}{member}")
            }
            0x13 | 0x2e | 0x52 | 0x54 | 0x55 => {
                let ty = self.object()?;
                format!("cast<{ty}>({})", self.expr(d)?)
            }
            0x17 => "self".into(),
            0x18 => {
                let skip = self.r.u32()?;
                format!("skip({skip}, {})", self.expr(d)?)
            }
            0x1b | 0x1c | 0x45 | 0x46 | 0x68 => {
                let name = if matches!(token, 0x1b | 0x45) {
                    self.name()?
                } else {
                    self.object()?
                };
                self.calls.push(name.clone());
                let args = self.args(0x16, depth)?;
                call(name, args)
            }
            0x1d => self.r.i32()?.to_string(),
            0x1e => format!("{:?}f", f32::from_bits(self.r.u32()?)),
            0x1f | 0x34 => self.string(token == 0x34)?,
            0x20 => self.object()?,
            0x21 => format!("name({:?})", self.name()?),
            0x22 | 0x23 | 0x2b | 0x41 => {
                let ty = match token {
                    0x22 => "rotator",
                    0x2b => "transform",
                    _ => "vector",
                };
                let mut v = vec![];
                for _ in 0..if token == 0x2b { 10 } else { 3 } {
                    v.push(if token == 0x41 {
                        f32::from_bits(self.r.u32()?).to_string()
                    } else {
                        f64::from_bits(self.r.u64()?).to_string()
                    });
                }
                format!("{ty}({})", v.join(", "))
            }
            0x24 | 0x2c => self.r.byte()?.to_string(),
            0x25 => "0".into(),
            0x26 => "1".into(),
            0x27 => "true".into(),
            0x28 => "false".into(),
            0x29 => match self.r.byte()? {
                0 => "text()".into(),
                1 => format!(
                    "text({}, {}, {})",
                    self.expr(d)?,
                    self.expr(d)?,
                    self.expr(d)?
                ),
                2 | 3 => format!("text({})", self.expr(d)?),
                4 => format!(
                    "stringTable({}, {}, {})",
                    self.object()?,
                    self.expr(d)?,
                    self.expr(d)?
                ),
                id => bail!("unknown text type {id}"),
            },
            0x2a | 0x2d => "None".into(),
            0x2f => {
                let ty = self.object()?;
                self.r.u32()?;
                format!("{ty}{{{}}}", self.args(0x30, depth)?.join(", "))
            }
            0x31 | 0x39 | 0x3b => {
                let lhs = self.expr(d)?;
                let end = if token == 0x31 {
                    0x32
                } else {
                    self.r.u32()?;
                    token + 1
                };
                format!("{lhs} = [{}]", self.args(end, depth)?.join(", "))
            }
            0x33 => format!("property({})", self.field()?),
            0x35 => (self.r.u64()? as i64).to_string(),
            0x36 => self.r.u64()?.to_string(),
            0x37 => format!("{:?}", f64::from_bits(self.r.u64()?)),
            0x38 => {
                let kind = self.r.byte()?;
                format!("cast_{kind:02X}({})", self.expr(d)?)
            }
            0x3d | 0x3f | 0x65 => {
                self.field()?;
                if token == 0x3f {
                    self.field()?;
                }
                self.r.u32()?;
                format!("[{}]", self.args(token + 1, depth)?.join(", "))
            }
            0x42 => {
                let field = self.field()?;
                format!("{}.{field}", self.expr(d)?)
            }
            0x4b => format!("delegate({})", self.name()?),
            0x4c => format!("push L{:04X}", self.r.u32()?),
            0x4d => "resume".into(),
            0x4e => format!("goto *{}", self.expr(d)?),
            0x4f => format!("if !({}) resume", self.expr(d)?),
            0x50 | 0x5a | 0x5e => "trace".into(),
            0x51 | 0x67 | 0x6d => self.expr(d)?,
            0x53 => "end".into(),
            // ASA serializes a pair of string expressions for this literal.
            0x6e => format!("literal_6E({}, {})", self.expr(d)?, self.expr(d)?),
            0x5b => format!("L{:04X}", self.r.u32()?),
            0x5c | 0x62 => format!("delegate_{token:02X}({}, {})", self.expr(d)?, self.expr(d)?),
            0x5d => format!("clear({})", self.expr(d)?),
            0x61 => format!(
                "bind({}, {}, {})",
                self.name()?,
                self.expr(d)?,
                self.expr(d)?
            ),
            0x63 => {
                let sig = self.object()?;
                let who = self.expr(d)?;
                format!("{who}.{sig}({})", self.args(0x16, depth)?.join(", "))
            }
            0x64 => format!("persistent.{} = {}", self.field()?, self.expr(d)?),
            0x69 => {
                let n = self.r.u16()?;
                let end = self.r.u32()?;
                let what = self.expr(d)?;
                let mut cases = Vec::new();
                for _ in 0..n {
                    let key = self.expr(d)?;
                    self.r.u32()?;
                    cases.push(format!("{key} => {}", self.expr(d)?));
                }
                cases.push(format!("_ => {}", self.expr(d)?));
                format!("switch {what} {{ {} }} -> L{end:04X}", cases.join(", "))
            }
            0x6b => format!("{}[{}]", self.expr(d)?, self.expr(d)?),
            _ => bail!("unsupported opcode 0x{token:02X} at script+0x{at:X}"),
        })
    }
}

fn call(name: String, args: Vec<String>) -> String {
    let op = match name.split('_').next().unwrap_or("") {
        "Less" => "<",
        "LessEqual" => "<=",
        "Greater" => ">",
        "GreaterEqual" => ">=",
        "EqualEqual" => "==",
        "NotEqual" => "!=",
        "Multiply" => "*",
        "Divide" => "/",
        "Add" => "+",
        "Subtract" => "-",
        "Percent" => "%",
        "BooleanAND" => "&&",
        "BooleanOR" => "||",
        _ => "",
    };
    if let [a, b] = args.as_slice()
        && !op.is_empty()
    {
        return format!("({a} {op} {b})");
    }
    format!("{name}({})", args.join(", "))
}

pub fn decode(pkg: &Package, export: &Export) -> Result<Script> {
    let body = pkg.body(export);
    let candidates = candidates_for(body)?;
    if candidates.len() == 1 {
        return decode_at(pkg, export, candidates[0]);
    }
    let mut valid = Vec::new();
    for candidate in candidates {
        let script = decode_at(pkg, export, candidate)?;
        if script.issue.is_none() {
            valid.push(script);
        }
    }
    ensure!(
        valid.len() == 1,
        "ambiguous script boundaries ({} valid candidates)",
        valid.len()
    );
    Ok(valid.remove(0))
}

fn decode_at(
    pkg: &Package,
    export: &Export,
    (start, n, expected): (usize, usize, usize),
) -> Result<Script> {
    let body = pkg.body(export);
    let mut dec = Decoder {
        pkg,
        r: Reader::new(&body[start..start + n]),
        delta: 0,
        calls: vec![],
        nodes: 0,
        tokens: String::new(),
    };
    let mut instructions = vec![];
    let mut issue = None;
    while dec.r.pos < n {
        let offset = start + dec.r.pos;
        let vm = dec.vm();
        let token = dec.r.b[dec.r.pos];
        match dec.expr(0) {
            Ok(pseudo) => {
                instructions.push(Instruction {
                    offset,
                    vm,
                    op: format!("{token:02X}"),
                    pseudo,
                    tokens: std::mem::take(&mut dec.tokens),
                    calls: std::mem::take(&mut dec.calls),
                });
                if token == 0x53 {
                    break;
                }
            }
            Err(e) => {
                issue = Some(format!("partial decode at export+0x{offset:X}: {e:#}"));
                break;
            }
        }
    }
    if issue.is_none()
        && (dec.r.pos != n
            || dec.vm() != expected
            || !instructions.last().is_some_and(|x| x.op == "53"))
    {
        issue = Some(format!(
            "length or terminator mismatch (disk {}/{n}, VM {}/{expected}). Check jump targets",
            dec.r.pos,
            dec.vm()
        ));
    }
    if issue.is_none() {
        let labels: BTreeSet<_> = instructions.iter().map(|ins| ins.vm).collect();
        for ins in &instructions {
            if matches!(ins.op.as_str(), "06" | "07" | "4C") {
                let target = index(body, ins.offset + 1)?;
                if !labels.contains(&target) {
                    issue = Some(format!(
                        "unresolved jump from L{:04X} to L{target:04X}",
                        ins.vm
                    ));
                    break;
                }
            }
        }
    }
    Ok(Script {
        function: export.name.clone(),
        start,
        serialized_bytes: n,
        vm_bytes: expected,
        instructions,
        issue,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn script(code: &[u8], vm: u32) -> Result<Script> {
        let mut b = Vec::new();
        b.extend_from_slice(&vm.to_le_bytes());
        b.extend_from_slice(&(code.len() as u32).to_le_bytes());
        b.extend_from_slice(code);
        b.extend_from_slice(&[0; 12]);
        let exp = Export {
            id: 0,
            name: "Test".into(),
            offset: 0,
            size: b.len(),
            class: "Function".into(),
            parent: "None".into(),
        };
        let p = Package {
            data: b,
            names: vec![],
            imports: vec![],
            exports: vec![],
            hash: String::new(),
            unversioned: false,
        };
        decode(&p, &exp)
    }
    #[test]
    fn checks_jump_targets_and_stop_marker() -> Result<()> {
        let valid = script(&[6, 5, 0, 0, 0, 4, 0x0b, 0x53], 8)?;
        assert!(valid.issue.is_none());
        assert_eq!(valid.instructions[0].pseudo, "goto L0005");
        assert!(script(&[6, 4, 0, 0, 0, 4, 0x0b, 0x53], 8)?.issue.is_some());
        assert!(script(&[4, 0x0b], 2).is_err());
        Ok(())
    }
    #[test]
    fn unknown_token_does_not_invent_following_code() -> Result<()> {
        let partial = script(&[0x25, 0xff, 0x25, 0x53], 4)?;
        assert_eq!(partial.instructions.len(), 1);
        assert!(partial.issue.unwrap().contains("0xFF"));
        Ok(())
    }
    #[test]
    fn checks_vm_lengths_and_truncated_operands() -> Result<()> {
        assert!(script(&[0x25, 0x53], 3)?.issue.is_some());
        assert!(script(&[0x37, 0x53], 2)?.issue.is_some());
        assert!(script(&[0x1d, 0x53, 0, 0, 0, 0x53], 6)?.issue.is_none());
        Ok(())
    }
}
