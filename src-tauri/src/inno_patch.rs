//! Read an unsigned Inno package without loading or executing its contents.
//! Only rewrite a verified plaintext AFR decode command. The public Inno
//! reader supplies the file index. We also check the storage layout ourselves.
use crate::patch::Answer;
use crc32fast::hash as crc;
use inno::Inno;
use liblzma_sys as lz;
use sha1::Sha1;
use sha2::{Digest, Sha256};
use std::{
    io::{Cursor, Read, Write},
    ops::Range,
    ptr,
};

const LAYOUT: &str = "Unsupported Inno layout. No changes were made.";
const NO_AFR: &str =
    "No compatible AFR decoder and arc.ini pair found. This installer needs a different diagnosis.";
const CHECK: &str = "An installer checksum or block size did not match. Check your download.";
const ENCRYPTED: &str =
    "This installer uses encrypted or external setup data. No patch was applied.";
const LIMIT: usize = 64 * 1024 * 1024;

type Package<'a> = Inno<Cursor<&'a [u8]>>;
fn guard(b: bool) -> Answer<()> {
    if b {
        Ok(())
    } else {
        Err(LAYOUT.into())
    }
}
fn range(bytes: &[u8], start: usize, len: usize) -> Answer<&[u8]> {
    bytes
        .get(start..start.checked_add(len).ok_or(LAYOUT)?)
        .ok_or_else(|| LAYOUT.into())
}
fn word(bytes: &[u8], i: usize) -> Answer<usize> {
    Ok(u32::from_le_bytes(range(bytes, i, 4)?.try_into().unwrap()) as usize)
}
fn wide(bytes: &[u8], i: usize) -> Answer<usize> {
    usize::try_from(u64::from_le_bytes(range(bytes, i, 8)?.try_into().unwrap()))
        .map_err(|_| LAYOUT.into())
}
fn set(bytes: &mut [u8], i: usize, n: usize, width: usize) -> Answer<()> {
    guard(width == 8 || (width == 4 && u32::try_from(n).is_ok()))?;
    bytes
        .get_mut(i..i + width)
        .ok_or(LAYOUT)?
        .copy_from_slice(&(n as u64).to_le_bytes()[..width]);
    Ok(())
}
fn digest(data: &[u8], n: usize) -> Answer<Vec<u8>> {
    match n {
        20 => Ok(Sha1::digest(data).to_vec()),
        32 => Ok(Sha256::digest(data).to_vec()),
        _ => Err(LAYOUT.into()),
    }
}
fn local_pe(data: &[u8]) -> Answer<()> {
    let pe = word(data, 0x3c)?;
    guard(data.starts_with(b"MZ") && range(data, pe, 4)? == b"PE\0\0")?;
    let base = pe + 24;
    let offset = match range(data, base, 2)? {
        [11, 1] => 96,
        [11, 2] => 112,
        _ => return Err(LAYOUT.into()),
    };
    if word(data, base + offset - 4)? > 4 && range(data, base + offset + 32, 8)? != [0; 8] {
        return Err(
            "The installer contains a digital signature. Signed files are left unchanged.".into(),
        );
    }
    Ok(())
}

// A stream includes its own LZMA property bytes. Keep the original dictionary
// and only change encoder tuning for the compressed configuration.
fn lzma(input: &[u8], props: &[u8], encode: bool, n: usize, cap: usize) -> Answer<Vec<u8>> {
    let is2 = props.len() == 1;
    guard(cap > 0 && cap <= LIMIT && (is2 || props.len() == 5))?;
    // SAFETY: the C preset initializes this zeroed plain options struct.
    let mut opt: lz::lzma_options_lzma = unsafe { std::mem::zeroed() };
    guard(unsafe { lz::lzma_lzma_preset(&mut opt, 6) } == 0)?;
    let id = if is2 {
        guard(props[0] <= 28)?;
        opt.dict_size = (2 | (props[0] as u32 & 1)) << (props[0] / 2 + 11);
        (opt.nice_len, opt.pb, opt.lc) = if n < 7 { (8, 0, 1) } else { (64, 1, 3) };
        lz::LZMA_FILTER_LZMA2
    } else {
        guard(props[0] == 0x5d)?;
        opt.dict_size = word(props, 1)? as u32;
        guard((4096..=67_108_864).contains(&opt.dict_size))?;
        opt.nice_len = 32;
        lz::LZMA_FILTER_LZMA1
    };
    let filters = [
        lz::lzma_filter {
            id,
            options: ptr::from_mut(&mut opt).cast(),
        },
        lz::lzma_filter {
            id: lz::LZMA_VLI_UNKNOWN,
            options: ptr::null_mut(),
        },
    ];
    let mut out = vec![0; cap];
    let (mut pos, mut used) = (0, 0);
    // SAFETY: actual slice lengths bound both buffers. Options and the
    // terminated filter array live until this synchronous call returns.
    let rc = unsafe {
        if encode {
            lz::lzma_raw_buffer_encode(
                filters.as_ptr(),
                ptr::null(),
                input.as_ptr(),
                input.len(),
                out.as_mut_ptr(),
                &mut pos,
                out.len(),
            )
        } else {
            lz::lzma_raw_buffer_decode(
                filters.as_ptr(),
                ptr::null(),
                input.as_ptr(),
                &mut used,
                input.len(),
                out.as_mut_ptr(),
                &mut pos,
                out.len(),
            )
        }
    };
    if rc != lz::LZMA_OK || (!encode && used != input.len()) {
        return Err(CHECK.into());
    }
    out.truncate(pos);
    Ok(out)
}
fn unpack(stream: &[u8], method: &str, cap: usize) -> Answer<Vec<u8>> {
    guard(cap > 0 && cap <= LIMIT)?;
    match method {
        "Stored" if stream.len() <= cap => Ok(stream.to_vec()),
        "LZMA1" | "LZMA2" => {
            let count = if method == "LZMA1" { 5 } else { 1 };
            let props = range(stream, 0, count)?;
            lzma(&stream[count..], props, false, 8, cap)
        }
        "Zlib" => {
            let mut buf = Vec::new();
            flate2::read::ZlibDecoder::new(stream)
                .take(cap as u64 + 1)
                .read_to_end(&mut buf)
                .map_err(|_| CHECK)?;
            guard(buf.len() <= cap)?;
            Ok(buf)
        }
        _ => Err("Unsupported compression for this installer.".into()),
    }
}
fn pack(data: &[u8], method: &str, prior: &[u8], n: usize) -> Answer<Vec<u8>> {
    match method {
        "Stored" => Ok(data.to_vec()),
        "LZMA1" | "LZMA2" => {
            let props = range(prior, 0, if method == "LZMA1" { 5 } else { 1 })?;
            let mut buf = props.to_vec();
            buf.extend(lzma(
                data,
                props,
                true,
                n,
                data.len() + data.len() / 4 + 8192,
            )?);
            Ok(buf)
        }
        "Zlib" => {
            let mut enc =
                flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
            enc.write_all(data).map_err(|_| CHECK)?;
            enc.finish().map_err(|_| CHECK.into())
        }
        _ => Err(LAYOUT.into()),
    }
}

struct Metadata {
    start: usize,
    end: usize,
    width: usize,
    method: &'static str,
    packed: Vec<u8>,
    table: Vec<u8>,
}
fn header(data: &[u8], pos: usize, width: usize) -> Answer<(usize, bool)> {
    let hdr = range(data, pos + 4, width + 1)?;
    guard(hdr[width] < 2 && word(data, pos)? == crc(hdr) as usize)?;
    let len = if width == 4 {
        word(hdr, 0)?
    } else {
        wide(hdr, 0)?
    };
    guard(len > 4 && len <= LIMIT && len <= data.len().saturating_sub(pos + 5 + width))?;
    Ok((pos + 5 + width + len, hdr[width] == 1))
}
impl Metadata {
    fn parse(data: &[u8], head: usize, engine: usize, long: bool) -> Answer<Self> {
        let width = if long { 8 } else { 4 };
        // After the version text, some releases include an encryption header.
        let (start, compressed) = (head + 64..=head + 192)
            .find_map(|p| {
                let (s, _) = header(data, p, width).ok()?;
                let (end, c) = header(data, s, width).ok()?;
                (end == engine).then_some((s, c))
            })
            .ok_or(LAYOUT)?;
        let method = if compressed { "LZMA1" } else { "Stored" };
        let mut packed = Vec::new();
        for block in data[start + width + 5..engine].chunks(4100) {
            guard(block.len() > 4 && word(block, 0)? == crc(&block[4..]) as usize)?;
            packed.extend_from_slice(&block[4..]);
        }
        let table = unpack(&packed, method, 4 << 20)?;
        Ok(Self {
            start,
            end: engine,
            width,
            method,
            packed,
            table,
        })
    }
    fn encode(&self) -> Answer<Vec<u8>> {
        let packed = pack(&self.table, self.method, &self.packed, 8)?;
        let mut out = vec![0; 5 + self.width];
        out[4 + self.width] = u8::from(self.method != "Stored");
        for c in packed.chunks(4096) {
            out.extend(crc(c).to_le_bytes());
            out.extend(c)
        }
        let len = out.len() - self.width - 5;
        set(&mut out, 4, len, self.width)?;
        let h = crc(&out[4..5 + self.width]);
        out[..4].copy_from_slice(&h.to_le_bytes());
        Ok(out)
    }
}

#[derive(Clone)]
struct Payload {
    range: Range<usize>,
    method: String,
    plain: Vec<u8>,
    file: Range<usize>,
}
fn payload(pkg: &Package, data: &[u8], idx: usize) -> Answer<Payload> {
    let items = pkg.file_locations();
    let item = items.get(idx).ok_or(LAYOUT)?;
    let chunk = item.chunk();
    let file = item.file();
    let start = chunk.start_offset();
    let mut unpacked = 0u64;
    for other in items.iter().filter(|it| it.chunk().start_offset() == start) {
        guard(
            other.chunk().original_size() == chunk.original_size()
                && other.file().offset() == unpacked
                && !other.chunk().is_encrypted(),
        )?;
        unpacked = unpacked.checked_add(other.file().size()).ok_or(LAYOUT)?;
    }
    guard(unpacked <= (48 << 20) && chunk.original_size() <= LIMIT as u64)?;
    let base = usize::try_from(pkg.setup_loader().data_offset()).map_err(|_| LAYOUT)?;
    guard(start <= data.len() as u64 && base <= data.len())?;
    let at = base + start as usize;
    guard(range(data, at, 4)? == b"zlb\x1a")?;
    let packed = range(data, at + 4, chunk.original_size() as usize)?;
    let method = chunk.compression().as_str().to_owned();
    let plain = unpack(packed, &method, unpacked as usize)?;
    guard(plain.len() == unpacked as usize)?;
    let file = file.offset() as usize..(file.offset() + file.size()) as usize;
    Ok(Payload {
        range: at + 4..at + 4 + packed.len(),
        method,
        plain,
        file,
    })
}

fn lookup(pkg: &Package, filename: &str) -> Answer<usize> {
    let mut found = None;
    for entry in pkg.file_entries() {
        let path = entry.destination().unwrap_or_default();
        if path
            .rsplit(['\\', '/'])
            .next()
            .is_some_and(|x| x.eq_ignore_ascii_case(filename))
        {
            let ix = entry.location() as usize;
            if found.is_some_and(|previous| previous != ix) {
                return Err(
                    "Multiple different copies of the helper were found. Nothing was changed."
                        .into(),
                );
            }
            found = Some(ix);
        }
    }
    found.ok_or_else(|| NO_AFR.to_string())
}

// Preserve all bytes except the worker argument, including original whitespace
// and line endings. Never edit an executable instruction or a validation check.
fn command(text: &str, n: usize) -> Answer<(String, String)> {
    let mut section = false;
    let mut at = 0;
    let mut edit = None;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim().trim_start_matches('\u{feff}');
        if trimmed.starts_with('[') {
            section = trimmed
                .to_ascii_lowercase()
                .starts_with("[external compressor:");
        } else if let Some((key, value)) = line.split_once('=') {
            if section && key.trim().eq_ignore_ascii_case("unpackcmd") {
                let mut parts = value.split_ascii_whitespace();
                let exe = parts
                    .next()
                    .unwrap_or("")
                    .trim_matches('"')
                    .to_ascii_lowercase();
                if matches!(
                    exe.as_str(),
                    "afr_x64.exe" | "afr_x32.exe" | "afr.exe" | "afr_x86.exe" | "afr_x64" | "afr"
                ) {
                    if edit.is_some() {
                        return Err(
                            "Multiple AFR commands need different settings. No patch was applied."
                                .into(),
                        );
                    }
                    let mode = parts.next().ok_or(LAYOUT)?;
                    if !mode.eq_ignore_ascii_case("d") {
                        return Err(NO_AFR.into());
                    }
                    if parts.any(|s| s.to_ascii_lowercase().starts_with("-t")) {
                        return Err("AFR already has an explicit thread setting. No second patch is needed.".into());
                    }
                    let index = at + (mode.as_ptr() as usize - line.as_ptr() as usize) + mode.len();
                    let name = if exe.ends_with(".exe") {
                        exe
                    } else {
                        exe + ".exe"
                    };
                    edit = Some((index, name));
                }
            }
        }
        at += line.len();
    }
    let (pos, name) = edit.ok_or(NO_AFR)?;
    let mut changed = text.to_string();
    changed.insert_str(pos, &format!(" -t{n}"));
    Ok((changed, name))
}

fn parse(data: &[u8]) -> Answer<Package<'_>> {
    local_pe(data)?;
    Inno::new(Cursor::new(data)).map_err(|_|"Could not read a supported Inno Setup package. Select the original installer or check the archives.".into())
}
fn validate_file(pkg: &Package, idx: usize, part: &Payload) -> Answer<Vec<u8>> {
    let f = pkg.file_locations()[idx].file();
    guard(!f.compression_filter().is_zlib())?;
    let mut raw = part.plain[part.file.clone()].to_vec();
    let buf = f.compression_filter().decode(&mut raw).map_err(|_| CHECK)?;
    let matches = if f.checksum().is_sha1() {
        f.checksum() == inno::entry::checksum::Checksum::new_sha1(Sha1::digest(&buf).into())
    } else {
        f.checksum() == inno::entry::checksum::Checksum::new_sha256(Sha256::digest(&buf).into())
    };
    if !matches {
        return Err(CHECK.into());
    }
    Ok(buf.into_owned())
}
fn change(old: usize, from: usize, to: usize) -> Answer<usize> {
    old.checked_add(to)
        .and_then(|v| v.checked_sub(from))
        .ok_or_else(|| LAYOUT.into())
}
fn rebuild(
    data: &[u8],
    pkg: &Package,
    idx: usize,
    chunk: Payload,
    new_file: &[u8],
    n: usize,
) -> Answer<Vec<u8>> {
    let loader = pkg.setup_loader();
    let base = usize::try_from(loader.data_offset()).map_err(|_| LAYOUT)?;
    let head = usize::try_from(loader.header_offset()).map_err(|_| LAYOUT)?;
    let engine = usize::try_from(loader.exe_offset()).map_err(|_| LAYOUT)?;
    guard(
        base > 0
            && base < head
            && head < engine
            && engine < data.len()
            && loader.minimum_setup_exe_size() == data.len() as i64
            && chunk.range.end <= head,
    )?;
    let width = match loader.revision() {
        1 => 4,
        2 => 8,
        _ => return Err(LAYOUT.into()),
    };
    let head_field = 24 + width * 2;
    let checksum = if width == 4 { 40 } else { 60 };
    let signature = loader.signature().as_array();
    let loc = memchr::memmem::find_iter(&data[..base], &signature)
        .find(|&i| {
            i + checksum + 4 <= base
                && word(data, i + checksum) == Ok(crc(&data[i..i + checksum]) as usize)
                && word(data, i + 16) == Ok(data.len())
                && word(data, i + head_field) == Ok(head)
                && word(data, i + 16 + width) == Ok(engine)
                && word(data, i + head_field + width) == Ok(base)
        })
        .ok_or(LAYOUT)?;

    let v = pkg.version();
    let wide_pos = (v.major(), v.minor(), v.patch()) >= (6, 5, 2);
    let mut meta = Metadata::parse(data, head, engine, (v.major(), v.minor()) >= (6, 7))?;
    let entries = pkg.file_locations();
    guard(
        !entries.is_empty()
            && entries.len() <= 32768
            && meta.table.len().is_multiple_of(entries.len()),
    )?;
    let stride = meta.table.len() / entries.len();
    let pointer_width = if wide_pos { 8 } else { 4 };
    let f_at = 8 + pointer_width;
    let digest_at = f_at + 24;
    let checksum_len = if entries[idx].file().checksum().is_sha1() {
        20
    } else {
        32
    };
    guard((digest_at + checksum_len + 17..=digest_at + checksum_len + 19).contains(&stride))?;
    let new_digest = digest(new_file, checksum_len)?;
    let mut plain = chunk.plain;
    plain.splice(chunk.file.clone(), new_file.iter().copied());
    let packed = pack(&plain, &chunk.method, &data[chunk.range.clone()], n)?;
    guard(unpack(&packed, &chunk.method, plain.len())? == plain)?;
    let origin = entries[idx].chunk().start_offset() as usize;
    for (j, entry) in entries.iter().enumerate() {
        let r = &mut meta.table[j * stride..(j + 1) * stride];
        let c = entry.chunk();
        let f = entry.file();
        if c.is_encrypted() || c.first_slice() != 0 || c.last_slice() != 0 {
            return Err(ENCRYPTED.into());
        }
        let at = if wide_pos { wide(r, 8)? } else { word(r, 8)? };
        let size = wide(r, f_at + 16)?;
        guard(
            at == c.start_offset() as usize
                && size == c.original_size() as usize
                && at < head - base
                && size <= head - base - at
                && range(data, base + at, 4)? == b"zlb\x1a"
                && wide(r, f_at)? == f.offset() as usize
                && wide(r, f_at + 8)? == f.size() as usize,
        )?;
        if at > origin {
            guard(base + at >= chunk.range.end)?;
            set(
                r,
                8,
                change(at, chunk.range.len(), packed.len())?,
                pointer_width,
            )?;
        } else if at < origin {
            guard(at + 4 + size <= origin)?;
        } else {
            set(r, f_at + 16, packed.len(), 8)?;
            if j == idx {
                set(r, f_at + 8, new_file.len(), 8)?;
                r[digest_at..digest_at + checksum_len].copy_from_slice(&new_digest);
            } else if f.offset() as usize >= chunk.file.end {
                set(
                    r,
                    f_at,
                    change(f.offset() as usize, chunk.file.len(), new_file.len())?,
                    8,
                )?;
            }
        }
    }
    let fresh = meta.encode()?;
    let mut out = Vec::with_capacity(data.len() + packed.len() + fresh.len());
    out.extend_from_slice(&data[..chunk.range.start]);
    out.extend(&packed);
    out.extend_from_slice(&data[chunk.range.end..meta.start]);
    out.extend(&fresh);
    let new_engine = out.len();
    out.extend_from_slice(&data[meta.end..]);
    let new_head = change(head, chunk.range.len(), packed.len())?;
    let total = out.len();
    set(&mut out, loc + 16, total, width)?;
    set(&mut out, loc + 16 + width, new_engine, width)?;
    set(&mut out, loc + head_field, new_head, width)?;
    let sum = crc(&out[loc..loc + checksum]);
    out[loc + checksum..loc + checksum + 4].copy_from_slice(&sum.to_le_bytes());

    // Re-open and verify the new installer. The setup engine and script must
    // match byte for byte. For solid blocks compare the entire decoded block.
    let after = parse(&out)?;
    guard(
        after.file_locations().len() == entries.len()
            && after.setup_loader().data_offset() == base as i64
            && after.setup_loader().exe_offset() == new_engine as i64
            && after.setup_loader().header_offset() == new_head as i64
            && lookup(&after, "arc.ini")? == idx
            && out[new_engine..] == data[engine..]
            && out[new_head..new_engine - fresh.len()] == data[head..meta.start],
    )?;
    for (k, (a, b)) in entries.iter().zip(after.file_locations()).enumerate() {
        if k != idx {
            guard(
                a.file().checksum() == b.file().checksum() && a.file().size() == b.file().size(),
            )?;
        }
    }
    let decoded = payload(&after, &out, idx)?;
    guard(decoded.plain == plain && validate_file(&after, idx, &decoded)? == new_file)?;
    Ok(out)
}

pub fn adapt(data: &[u8], n: usize) -> Answer<(Vec<u8>, String)> {
    guard((1..=8).contains(&n))?;
    let pkg = parse(data)?;
    let entries = pkg.file_locations();
    let idx = lookup(&pkg, "arc.ini")?;
    if lookup(&pkg, "unarc.dll").is_err() && lookup(&pkg, "isdone.dll").is_err() {
        return Err(NO_AFR.into());
    }
    let f = entries.get(idx).ok_or(LAYOUT)?.file();
    guard(f.size() <= 524288 && f.compression_filter().is_no_filter())?;
    let cfg = payload(&pkg, data, idx)?;
    let ini = validate_file(&pkg, idx, &cfg)?;
    let (new, helper) = command(std::str::from_utf8(&ini).map_err(|_| LAYOUT)?, n)?;
    let helper_idx = lookup(&pkg, &helper)?;
    let part = payload(&pkg, data, helper_idx)?;
    let afr = validate_file(&pkg, helper_idx, &part)?;
    if !afr.starts_with(b"MZ") || memchr::memmem::find(&afr, b"Use N threads (1-16").is_none() {
        return Err(
            "The bundled AFR version has no recognized worker option. No changes were made.".into(),
        );
    }
    let version = format!("Inno Setup {}  /  {}", pkg.version(), helper);
    let copy = rebuild(data, &pkg, idx, cfg, new.as_bytes(), n)?;
    Ok((copy, version))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn variants() {
        for name in ["afr_x64.exe", "AFR.exe", "AFR_x32.exe"] {
            let cmd =
                format!("[External compressor:afr]\r\nUnpackCmd = \"{name}\"  d  #in #out\r\n");
            assert_eq!(command(&cmd, 3).unwrap().0, cmd.replace(" d  ", " d -t3  "));
        }
        assert!(command(
            "[External compressor:afr]\nunpackcmd = AFR_x64.exe d -t4 #in #out",
            4
        )
        .is_err());
        assert!(command("[External compressor:srep]\nunpackcmd = srep d #in #out", 8).is_err());
    }
    #[test]
    #[ignore = "local installer required"]
    fn different_layouts() {
        let data = std::fs::read(std::env::var_os("AFR_TEST_SOURCE").unwrap()).unwrap();
        let p = parse(&data).unwrap();
        let idx = lookup(&p, "arc.ini").unwrap();
        let ini = payload(&p, &data, idx).unwrap();
        let file = validate_file(&p, idx, &ini).unwrap();
        let mut changed_size = false;
        for pad in [1, 33, 1030] {
            let mut custom = file.clone();
            custom.extend_from_slice(b"\r\n; compatibility fixture ");
            for j in 0..pad {
                custom.push(b'a' + (j % 26) as u8);
            }
            let other = rebuild(&data, &p, idx, ini.clone(), &custom, 8).unwrap();
            changed_size |= other.len() != data.len();
            assert_ne!(other, data);
            let (copy, _) = adapt(&other, 3).unwrap();
            let info = parse(&copy).unwrap();
            let contents = validate_file(&info, idx, &payload(&info, &copy, idx).unwrap()).unwrap();
            assert!(String::from_utf8(contents).unwrap().contains(" -t3 #in"));
            assert!(adapt(&copy, 8).is_err());
        }
        assert!(changed_size);
    }
}
