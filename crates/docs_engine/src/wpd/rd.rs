//! Checked little-endian reads.

pub fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    let s = b.get(i..i.checked_add(2)?)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

pub fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    let s = b.get(i..i.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// A cursor: reads past the end give `None` and stay at the end.
pub struct Cur<'a> {
    pub b: &'a [u8],
    pub i: usize,
}

impl<'a> Cur<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        Self { b, i: 0 }
    }

    pub fn skip(&mut self, n: usize) {
        self.i = self.i.saturating_add(n).min(self.b.len());
    }

    pub fn u8(&mut self) -> Option<u8> {
        let v = self.b.get(self.i).copied()?;
        self.i += 1;
        Some(v)
    }

    pub fn u16(&mut self) -> Option<u16> {
        let v = u16_at(self.b, self.i)?;
        self.i += 2;
        Some(v)
    }

    pub fn i16(&mut self) -> Option<i16> {
        self.u16().map(|v| v as i16)
    }

    pub fn u32(&mut self) -> Option<u32> {
        let v = u32_at(self.b, self.i)?;
        self.i += 4;
        Some(v)
    }

    pub fn rgb(&mut self) -> Option<[u8; 3]> {
        Some([self.u8()?, self.u8()?, self.u8()?])
    }

    /// A block that starts with its own length (16 bits).
    pub fn sized(&mut self) -> Option<Cur<'a>> {
        let n = usize::from(self.u16()?);
        let s = self.b.get(self.i..self.i.checked_add(n)?)?;
        self.i += n;
        Some(Cur::new(s))
    }
}
