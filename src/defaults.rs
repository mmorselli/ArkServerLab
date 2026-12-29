//! UE5 full property tags. Unknown payloads are skipped by the declared size.
use crate::{
    read::*,
    zen::{Export, Package},
};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Serialize, Debug)]
pub struct Property {
    pub name: String,
    pub kind: String,
    pub offset: usize,
    pub size: usize,
    pub value: Value,
}

#[derive(Serialize)]
pub struct Defaults {
    pub export: String,
    pub properties: Vec<Property>,
    pub issue: Option<String>,
}

struct Type {
    name: String,
    children: Vec<Type>,
}
impl Type {
    fn parse(p: &Package, r: &mut Reader<'_>, depth: usize) -> Result<Self> {
        ensure!(depth <= 16, "type nesting limit exceeded");
        let name = p.name(r)?;
        let n = r.u32()?;
        ensure!(n <= 32, "too many type parameters");
        let children = (0..n)
            .map(|_| Self::parse(p, r, depth + 1))
            .collect::<Result<_>>()?;
        Ok(Self { name, children })
    }
    fn label(&self) -> String {
        if self.children.is_empty() {
            return self.name.clone();
        }
        format!(
            "{}<{}>",
            self.name,
            self.children
                .iter()
                .map(|t| t.label())
                .collect::<Vec<_>>()
                .join(", ")
        )
    }
}

fn soft(p: &Package, r: &mut Reader<'_>) -> Result<Value> {
    let package = p.name(r)?;
    let asset = p.name(r)?;
    let subpath = r.string()?;
    Ok(json!({"package":package,"asset":asset,"subpath":subpath}))
}

fn vector(r: &mut Reader<'_>, fields: &[&str], single: bool) -> Result<Value> {
    let mut obj = serde_json::Map::new();
    for field in fields {
        let v = if single {
            f32::from_bits(r.u32()?) as f64
        } else {
            f64::from_bits(r.u64()?)
        };
        obj.insert((*field).into(), json!(v));
    }
    Ok(Value::Object(obj))
}

fn count(r: &mut Reader<'_>) -> Result<u32> {
    let n = r.u32()?;
    ensure!(n <= 100_000, "container size exceeds limit ({n})");
    Ok(n)
}

fn value(p: &Package, r: &mut Reader<'_>, ty: &Type, depth: usize, flags: u8) -> Result<Value> {
    ensure!(depth < 16, "value nesting limit exceeded");
    Ok(match ty.name.as_str() {
        "FloatProperty" => json!(f32::from_bits(r.u32()?)),
        "DoubleProperty" => json!(f64::from_bits(r.u64()?)),
        "IntProperty" => json!(r.i32()?),
        "Int16Property" => json!(r.u16()? as i16),
        "Int8Property" => json!(r.byte()? as i8),
        "Int64Property" => json!(r.u64()? as i64),
        "UInt64Property" => json!(r.u64()?),
        "UInt32Property" => json!(r.u32()?),
        "UInt16Property" => json!(r.u16()?),
        "BoolProperty" if r.b.is_empty() => json!(flags & 16 != 0),
        "BoolProperty" => json!(r.byte()? != 0),
        "ByteProperty" if ty.children.is_empty() => json!(r.byte()?),
        "ByteProperty" | "EnumProperty" | "NameProperty" => json!(p.name(r)?),
        "StrProperty" => json!(r.string()?),
        "ObjectProperty" | "ClassProperty" | "WeakObjectProperty" | "ObjectPtrProperty" => {
            json!(p.object(r.i32()?)?)
        }
        "SoftObjectProperty" | "SoftClassProperty" => soft(p, r)?,
        "MulticastInlineDelegateProperty" | "MulticastDelegateProperty" | "DelegateProperty" => {
            let n = if ty.name == "DelegateProperty" {
                1
            } else {
                count(r)?
            };
            let mut list = Vec::new();
            for _ in 0..n {
                list.push(json!({"object":p.object(r.i32()?)?,"function":p.name(r)?}));
            }
            Value::Array(list)
        }
        "MapProperty" | "SetProperty" => {
            let key = ty.children.first().context("missing key type")?;
            let mut removed = vec![];
            for _ in 0..count(r)? {
                removed.push(value(p, r, key, depth + 1, 0)?);
            }
            let mut entries = vec![];
            for _ in 0..count(r)? {
                let k = value(p, r, key, depth + 1, 0)?;
                if ty.name == "MapProperty" {
                    let val = ty.children.get(1).context("missing value type")?;
                    entries.push(json!({"key":k,"value":value(p,r,val,depth+1,0)?}));
                } else {
                    entries.push(k);
                }
            }
            json!({"removed":removed,"entries":entries})
        }
        "ArrayProperty" => {
            let child = ty.children.first().context("missing array element type")?;
            let n = count(r)?;
            let mut rows = Vec::new();
            for _ in 0..n {
                rows.push(value(p, r, child, depth + 1, 0)?);
            }
            Value::Array(rows)
        }
        "StructProperty" => {
            let kind = ty.children.first().map_or("", |t| t.name.as_str());
            match kind {
                "Vector" | "Vector3d" | "Vector3f" => {
                    return vector(r, &["x", "y", "z"], kind == "Vector3f");
                }
                "Vector2D" | "Vector2f" => return vector(r, &["x", "y"], kind == "Vector2f"),
                "Rotator" | "Rotator3f" => {
                    return vector(r, &["pitch", "yaw", "roll"], kind == "Rotator3f");
                }
                "LinearColor" => return vector(r, &["r", "g", "b", "a"], true),
                "Quat" | "Quat4f" => return vector(r, &["x", "y", "z", "w"], kind == "Quat4f"),
                "Transform" | "Transform3f" => {
                    let f = kind == "Transform3f";
                    let rotation = vector(r, &["x", "y", "z", "w"], f)?;
                    let translation = vector(r, &["x", "y", "z"], f)?;
                    let scale = vector(r, &["x", "y", "z"], f)?;
                    return Ok(
                        json!({"rotation":rotation,"translation":translation,"scale":scale}),
                    );
                }
                "SoftObjectPath" | "SoftClassPath" => return soft(p, r),
                _ if flags & 8 != 0 => bail!("unsupported native struct {kind}"),
                _ => (),
            }
            let mut fields = serde_json::Map::new();
            while let Some(prop) = property(p, r, depth + 1)? {
                fields.insert(prop.name, prop.value);
            }
            Value::Object(fields)
        }
        other => bail!("could not decode type {other}"),
    })
}

fn property(p: &Package, r: &mut Reader<'_>, depth: usize) -> Result<Option<Property>> {
    let offset = r.pos;
    let mut name = p.name(r)?;
    if name == "None" {
        return Ok(None);
    }
    let ty = Type::parse(p, r, 0)?;
    let size = r.u32()? as usize;
    let flags = r.byte()?;
    if flags & 1 != 0 {
        name = format!("{}[{}]", name, r.u32()?);
    }
    if flags & 2 != 0 {
        r.take(16)?;
    }
    ensure!(flags & 4 == 0, "unsupported tag extension for {name}");
    let payload = r.take(size)?;
    let mut nested = Reader::new(payload);
    let parsed = if flags & 0x20 != 0 {
        json!({"undecoded":"native/skipped"})
    } else {
        match value(p, &mut nested, &ty, depth, flags) {
            Ok(v) if nested.pos == size => v,
            Ok(_) => json!({"undecoded":"unexpected payload size"}),
            Err(e) => json!({"undecoded":e.to_string()}),
        }
    };
    Ok(Some(Property {
        name,
        kind: ty.label(),
        offset,
        size,
        value: parsed,
    }))
}

pub fn read(p: &Package, export: Option<&str>) -> Result<Defaults> {
    ensure!(
        !p.unversioned,
        "untagged properties require an external schema"
    );
    let e: &Export = p
        .exports
        .iter()
        .find(|e| match export {
            Some(name) => name.eq_ignore_ascii_case(&e.name),
            None => e.name.starts_with("Default__"),
        })
        .context("requested export or class default object not found")?;
    let mut r = Reader::new(p.body(e));
    ensure!(r.byte()? == 0, "unsupported UObject prefix");
    let mut out = Defaults {
        export: e.name.clone(),
        properties: vec![],
        issue: None,
    };
    loop {
        let at = r.pos;
        match property(p, &mut r, 0) {
            Ok(Some(v)) => out.properties.push(v),
            Ok(None) => break,
            Err(e) => {
                out.issue = Some(format!("tag at export+0x{at:X}: {e:#}"));
                break;
            }
        }
    }
    Ok(out)
}
