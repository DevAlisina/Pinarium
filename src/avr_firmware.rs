//! AVR program-memory image loading.

type Segment = (usize, Vec<u8>);

pub(crate) fn segments(offset: usize, data: &[u8], capacity: usize, eeprom:usize) -> Result<Vec<Segment>, String> {
    if data.is_empty() || data.len() > 1024 * 1024 {
        return Err("invalid AVR firmware size".into());
    }
    let formatted = data.starts_with(b"\x7fELF") || data.starts_with(b":");
    if formatted && offset != 0 { return Err("AVR ELF/HEX images require offset zero".into()); }
    let mut result = if data.starts_with(b"\x7fELF") {
        elf(data, capacity)?
    } else if data.starts_with(b":") {
        hex(data)?
    } else {
        vec![(offset, data.to_vec())]
    };
    result.sort_by_key(|(address, _)| *address);
    let mut end = 0usize;
    for (address, bytes) in &result {
        let next = address.checked_add(bytes.len()).ok_or("AVR flash offset overflow")?;
        let valid=match *address{
            0x810000..=0x81ffff=>next<=0x810000+eeprom,
            0x820000..=0x82ffff=>next<=0x820003,
            0x830000=>next==0x830001,
            _=>next<=capacity
        };
        if *address < end || !valid {
            return Err("AVR memory image overlaps or exceeds capacity".into());
        }
        end = next;
    }
    if result.is_empty() { return Err("AVR image has no program data".into()); }
    Ok(result)
}

fn hex(data: &[u8]) -> Result<Vec<Segment>, String> {
    let text = std::str::from_utf8(data).map_err(|_| "invalid Intel HEX encoding")?;
    let mut base = 0usize;
    let mut result = Vec::new();
    let mut eof = false;
    for line in text.lines().map(str::trim).filter(|s| !s.is_empty()) {
        if eof { return Err("data after Intel HEX EOF".into()); }
        let line = line.strip_prefix(':').ok_or("invalid Intel HEX record")?;
        if !line.is_ascii() || line.len() < 10 || line.len() % 2 != 0 {
            return Err("invalid Intel HEX record length".into());
        }
        let bytes = (0..line.len()).step_by(2).map(|i|
            u8::from_str_radix(&line[i..i+2],16).map_err(|_| "invalid Intel HEX byte"))
            .collect::<Result<Vec<_>,_>>()?;
        if bytes.len() != bytes[0] as usize + 5 || bytes.iter().fold(0u8, |sum, v| sum.wrapping_add(*v)) != 0 {
            return Err("invalid Intel HEX length or checksum".into());
        }
        let address = u16::from_be_bytes([bytes[1],bytes[2]]) as usize;
        let payload = &bytes[4..bytes.len()-1];
        match (bytes[3], payload.len(), address) {
            (0, _, _) => {
                if !payload.is_empty() {
                    result.push((base.checked_add(address).ok_or("Intel HEX address overflow")?, payload.to_vec()));
                }
            }
            (1, 0, 0) => eof = true,
            (2, 2, 0) => base = (u16::from_be_bytes([payload[0],payload[1]]) as usize) << 4,
            (4, 2, 0) => base = (u16::from_be_bytes([payload[0],payload[1]]) as usize) << 16,
            (3 | 5, 4, 0) => {},
            _ => return Err("unsupported Intel HEX record".into()),
        }
    }
    if !eof { return Err("missing Intel HEX EOF".into()); }
    Ok(result)
}

fn elf(data: &[u8], capacity: usize) -> Result<Vec<Segment>, String> {
    let get = |at: usize, n: usize| -> Result<&[u8], String> {
        data.get(at..at.checked_add(n).ok_or("ELF offset overflow")?).ok_or("truncated ELF".into())
    };
    let u16_at = |at| -> Result<u16,String> { Ok(u16::from_le_bytes(get(at,2)?.try_into().unwrap())) };
    let u32_at = |at| -> Result<u32,String> { Ok(u32::from_le_bytes(get(at,4)?.try_into().unwrap())) };
    if get(4,3)? != [1,1,1] || u16_at(16)? != 2 || u16_at(18)? != 83 {
        return Err("expected a little-endian executable AVR ELF32 image".into());
    }
    let start = u32_at(28)? as usize;
    let size = u16_at(42)? as usize;
    let count = u16_at(44)? as usize;
    if size < 32 || count == 0 || count > 1024 { return Err("invalid ELF program header table".into()); }
    let mut result = Vec::new();
    for i in 0..count {
        let at = start.checked_add(i.checked_mul(size).ok_or("ELF header overflow")?).ok_or("ELF header overflow")?;
        get(at,32)?;
        if u32_at(at)? != 1 { continue; }
        let address = u32_at(at+12)? as usize;
        let length = u32_at(at+16)? as usize;
        if length == 0 { continue; }
        let bytes = get(u32_at(at+4)? as usize, length)?;
        if (0x800000..0x810000).contains(&address) || address>=0x840000 {continue}
        if address<0x800000 && address>=capacity {return Err("AVR ELF segment outside program memory".into())}
        if address<0x810000 {result.push((address,bytes.to_vec()));}
    }
    // EEPROM, fuse and lock sections can be present without a loadable program header.
    let shoff=u32_at(32)? as usize;
    let shsize=u16_at(46)? as usize;
    let shcount=u16_at(48)? as usize;
    if shcount>0 {
        if shsize<40 || shcount>4096{return Err("invalid ELF section table".into())}
        for i in 0..shcount {
            let at=shoff.checked_add(i.checked_mul(shsize).ok_or("ELF section overflow")?).ok_or("ELF section overflow")?;
            get(at,40)?;
            let address=u32_at(at+12)? as usize;
            let length=u32_at(at+20)? as usize;
            if !(0x810000..0x840000).contains(&address)||length==0||u32_at(at+4)?==8{continue}
            result.push((address,get(u32_at(at+16)? as usize,length)?.to_vec()));
        }
    }
    // Stripped executables may describe nonvolatile memory only in program headers.
    for i in 0..count {
        let at=start+i*size;
        if u32_at(at)?!=1{continue}
        let address=u32_at(at+12)? as usize;
        let length=u32_at(at+16)? as usize;
        if !(0x810000..0x840000).contains(&address)||length==0{continue}
        if result.iter().any(|(a,bytes)|*a>=address && *a<address.saturating_add(length) && a.saturating_add(bytes.len())<=address.saturating_add(length)){continue}
        result.push((address,get(u32_at(at+4)? as usize,length)?.to_vec()));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_hex_and_binary() {
        assert_eq!(segments(0,b":0200000000C03E\n:00000001FF\n",32768,1024).unwrap(), vec![(0,vec![0,0xc0])]);
        assert!(segments(0,b":0200000000C03F\n:00000001FF\n",32768,1024).is_err());
        assert!(segments(0,b":0200000000C03E\n",32768,1024).is_err());
        assert!(segments(32767,&[0,1],32768,1024).is_err());
        assert_eq!(segments(2,&[0,1],32768,1024).unwrap(),vec![(2,vec![0,1])]);
    }
}
