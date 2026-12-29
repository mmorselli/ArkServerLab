//! Bounds checked primitives shared by the directory, Zen and Kismet readers.
use anyhow::{Context, Result, ensure};

pub fn slice(b: &[u8], at: usize, n: usize) -> Result<&[u8]> {
    b.get(at..at.saturating_add(n))
        .with_context(|| format!("truncated data at 0x{at:X}, requested {n} bytes"))
}
pub fn u32_at(b: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(slice(b, at, 4)?.try_into()?))
}
pub fn index(b: &[u8], at: usize) -> Result<usize> {
    Ok(u32_at(b, at)? as usize)
}

#[derive(Clone, Copy)]
pub struct Reader<'a> {
    pub b: &'a [u8],
    pub pos: usize,
}
impl<'a> Reader<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        Self { b, pos: 0 }
    }
    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let data = slice(self.b, self.pos, n)?;
        self.pos += n;
        Ok(data)
    }
    pub fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    pub fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into()?))
    }
    pub fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }
    pub fn i32(&mut self) -> Result<i32> {
        Ok(self.u32()? as i32)
    }
    pub fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into()?))
    }
    pub fn string(&mut self) -> Result<String> {
        let n = self.i32()?;
        ensure!(n.unsigned_abs() <= 1_048_576, "FString too long");
        if n < 0 {
            Ok(wide(self.take((-n as usize) * 2)?)?
                .trim_end_matches('\0')
                .to_string())
        } else {
            Ok(std::str::from_utf8(self.take(n as usize)?)?
                .trim_end_matches('\0')
                .to_string())
        }
    }
}

pub fn wide(data: &[u8]) -> Result<String> {
    let (units, tail) = data.as_chunks::<2>();
    ensure!(tail.is_empty(), "odd byte count in UTF-16 data");
    Ok(String::from_utf16(
        &units
            .iter()
            .copied()
            .map(u16::from_le_bytes)
            .collect::<Vec<_>>(),
    )?)
}

pub fn name_batch(r: &mut Reader<'_>) -> Result<Vec<String>> {
    let count = r.u32()? as usize;
    if count == 0 {
        return Ok(vec![]);
    }
    ensure!(count <= 2_000_000, "too many names in package");
    let bytes = r.u32()? as usize;
    r.take(8 + 8 * count)?; // hash version and name hashes
    let headers = r.take(2 * count)?;
    let mut data = Reader::new(r.take(bytes)?);
    let mut names = Vec::with_capacity(count);
    for pair in headers.as_chunks::<2>().0 {
        let header = u16::from_be_bytes(*pair);
        let len = (header & 0x7fff) as usize;
        names.push(if header & 0x8000 != 0 {
            wide(data.take(2 * len)?)?
        } else {
            std::str::from_utf8(data.take(len)?)?.to_owned()
        });
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_truncated_data() {
        assert!(Reader::new(&[1, 2]).u32().is_err());
        assert!(wide(&[1]).is_err());
        assert!(Reader::new(&[0, 0, 0, 128]).string().is_err());
        assert!(name_batch(&mut Reader::new(&[255; 8])).is_err());
        assert!(slice(&[0], usize::MAX, 9).is_err());
    }
    #[test]
    fn mixed_name_batch() -> Result<()> {
        let mut b = vec![0; 32];
        b[0] = 2;
        b[4] = 5;
        b.extend_from_slice(&[0, 3, 128, 1, 65, 66, 67, 0xbb, 0x03]);
        assert_eq!(name_batch(&mut Reader::new(&b))?, ["ABC", "λ"]);
        Ok(())
    }
}
