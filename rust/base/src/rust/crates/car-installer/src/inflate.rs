//! RFC 1951 for the verified setup ZIP. A stream has exactly one end
//! and exactly the output size promised by its central directory.
use super::archive::{Bad, Result};

struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
    word: u32,
    held: u32,
}
impl Bits<'_> {
    fn read(&mut self, n: u32) -> Result<u32> {
        while self.held < n {
            self.word |= u32::from(*self.bytes.get(self.at).ok_or(Bad)?) << self.held;
            self.at += 1;
            self.held += 8;
        }
        let result = self.word & ((1 << n) - 1);
        self.word >>= n;
        self.held -= n;
        Ok(result)
    }
    fn stored(&mut self, out: &mut Vec<u8>, limit: usize) -> Result<()> {
        self.held = 0;
        self.word = 0;
        let n = self.read(16)?;
        if n ^ self.read(16)? != 0xffff || n as usize > limit - out.len() {
            return Err(Bad);
        }
        let end = self.at + n as usize;
        let block = self.bytes.get(self.at..end).ok_or(Bad)?;
        reserve(out, limit, n as usize)?;
        out.extend_from_slice(block);
        self.at = end;
        Ok(())
    }
}

// The symbols at each depth are consecutive in canonical order. A
// singleton with one bit is permitted for literal and distance tables.
struct Codes {
    counts: [u32; 16],
    order: Vec<usize>,
}
impl Codes {
    fn new(lengths: &[u8], alphabet: bool) -> Result<Self> {
        let mut counts = [0; 16];
        for &n in lengths {
            if n != 0 {
                *counts.get_mut(n as usize).ok_or(Bad)? += 1;
            }
        }
        let mut left = 1u32;
        let mut order = Vec::with_capacity(lengths.len());
        for (n, &count) in counts.iter().enumerate().skip(1) {
            left = (left * 2).checked_sub(count).ok_or(Bad)?;
            for (i, &bits) in lengths.iter().enumerate() {
                if usize::from(bits) == n {
                    order.push(i)
                }
            }
        }
        if left != 0 && (alphabet || order.len() != counts[1] as usize) {
            return Err(Bad);
        }
        Ok(Self { counts, order })
    }
    fn next(&self, b: &mut Bits<'_>) -> Result<usize> {
        let mut index = 0;
        let mut code = 0;
        for &n in &self.counts[1..] {
            code = (code << 1) | b.read(1)?;
            if code < n {
                return self.order.get(index + code as usize).copied().ok_or(Bad);
            }
            code -= n;
            index += n as usize;
        }
        Err(Bad)
    }
}

fn dynamic(b: &mut Bits<'_>) -> Result<(Codes, Codes)> {
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let literals = b.read(5)? as usize + 257;
    let distances = b.read(5)? as usize + 1;
    if literals > 286 || distances > 30 {
        return Err(Bad);
    }
    let count = b.read(4)? as usize + 4;
    let mut lengths = [0u8; 19];
    for &n in &ORDER[..count] {
        lengths[n] = b.read(3)? as u8
    }
    let table = Codes::new(&lengths, true)?;
    let total = literals + distances;
    let mut all = Vec::with_capacity(total);
    while all.len() < total {
        let (value, repeats) = match table.next(b)? {
            v @ 0..=15 => (v as u8, 1),
            16 => (*all.last().ok_or(Bad)?, b.read(2)? + 3),
            17 => (0, b.read(3)? + 3),
            18 => (0, b.read(7)? + 11),
            _ => return Err(Bad),
        };
        let end = all.len() + repeats as usize;
        if end > total {
            return Err(Bad);
        }
        all.resize(end, value)
    }
    if all[256] == 0 {
        return Err(Bad);
    }
    Ok((
        Codes::new(&all[..literals], false)?,
        Codes::new(&all[literals..], false)?,
    ))
}

fn reserve(out: &mut Vec<u8>, limit: usize, n: usize) -> Result<()> {
    if n > limit - out.len() {
        return Err(Bad);
    }
    if out.capacity() - out.len() < n {
        let step = out.capacity().max(4096).max(n).min(limit - out.len());
        out.try_reserve_exact(step).map_err(|_| Bad)?;
    }
    Ok(())
}

fn compressed(
    b: &mut Bits<'_>,
    out: &mut Vec<u8>,
    limit: usize,
    lit: &Codes,
    dist: &Codes,
) -> Result<()> {
    const BASE: [usize; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    loop {
        match lit.next(b)? {
            byte @ 0..=255 => {
                reserve(out, limit, 1)?;
                out.push(byte as u8)
            }
            256 => return Ok(()),
            symbol @ 257..=285 => {
                let i = symbol - 257;
                let extra = if i < 8 || i == 28 { 0 } else { i / 4 - 1 };
                let len = BASE[i] + b.read(extra as u32)? as usize;
                let symbol = dist.next(b)?;
                let back = match symbol {
                    0..=3 => symbol + 1,
                    4..=29 => {
                        let bits = symbol / 2 - 1;
                        ((2 + symbol % 2) << bits) + 1 + b.read(bits as u32)? as usize
                    }
                    _ => return Err(Bad),
                };
                if back > out.len() {
                    return Err(Bad);
                }
                reserve(out, limit, len)?;
                for _ in 0..len {
                    out.push(out[out.len() - back])
                }
            }
            _ => return Err(Bad),
        }
    }
}

pub(super) fn decode(data: &[u8], size: usize) -> Result<Vec<u8>> {
    let mut bits = Bits {
        bytes: data,
        at: 0,
        held: 0,
        word: 0,
    };
    let mut out = Vec::new();
    let mut fixed = None;
    loop {
        let last = bits.read(1)?;
        match bits.read(2)? {
            0 => bits.stored(&mut out, size)?,
            1 => {
                if fixed.is_none() {
                    let mut lengths = [8; 288];
                    lengths[144..256].fill(9);
                    lengths[256..280].fill(7);
                    fixed = Some((Codes::new(&lengths, false)?, Codes::new(&[5; 32], false)?))
                }
                let (lit, dist) = fixed.as_ref().ok_or(Bad)?;
                compressed(&mut bits, &mut out, size, lit, dist)?
            }
            2 => {
                let (lit, dist) = dynamic(&mut bits)?;
                compressed(&mut bits, &mut out, size, &lit, &dist)?
            }
            _ => return Err(Bad),
        }
        if last != 0 {
            break;
        }
    }
    if out.len() != size || bits.at != data.len() {
        return Err(Bad);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn malformed_blocks_do_not_read_before_the_start_or_grow_past_the_entry() {
        for invalid in [
            &[7][..],
            &[3, 2, 0],
            &[1, 1, 0, 0, 0, 0],
            &[5, 0, 0, 0],
            &[3, 0, 0],
        ] {
            assert!(decode(invalid, 0).is_err())
        }
        let stored = [1, 3, 0, 252, 255, b'a', b'b', b'c'];
        for n in 0..stored.len() {
            assert!(decode(&stored[..n], 3).is_err())
        }
        assert_eq!(decode(&stored, 3).unwrap(), b"abc");
        for n in [0, 1, 2, 4, usize::MAX] {
            assert!(decode(&stored, n).is_err())
        }
        assert!(Codes::new(&[1, 1, 1], false).is_err());
        assert!(Codes::new(&[2, 2], false).is_err());
        assert!(Codes::new(&[1], true).is_err());
    }
}
