//! File handoff, input binding, output verification and repeat runs.
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Seek, Write},
    path::{Component, Path, PathBuf, Prefix},
};
use tempfile::NamedTempFile;
pub const NAME: &str = "Setup_patched.exe";
const MAX: usize = 256 * 1024 * 1024;
pub const SOURCE: &str = "5efd434b260e5a64554d48eaa6b0e789fa5dcc66025e5837df36635703580ff0";
const EXPECTED: [&str; 8] = [
    "b67ec7b00dd58ab32b3d5f95995fc7fdda034b075aea78ac78188d8fd4300dda",
    "f6f6c9448bacbf42240de871aa4a4389e78633b37ab0eb0af2d6fc63e08eec47",
    "713df497b39720f9f1b5dca3eb2bd67159810820c9e692fa18f9f0b3827ac00a",
    "f0ef63d992922c4ede08b93c9cb36d6456278aeff44175c9857225a4ca8f8917",
    "f86614d8d3c657879372ae37ac8d882f29dc7ff3edd3df27888c77f343e37b4e",
    "2e59ac5ca4821285b7e66cee3de6b52d67f6b278c414e8cdd80db48b552c983f",
    "de4e000f97f89958c0df156497f2ec27b1ca512fcc4317ef64995ce80df89b8f",
    "ab1ade00fe009d49f27dd1cd4c83d8b881d01f868b0d3746a99f1163892443f8",
];

const MISMATCH: &str = "Select an original Inno Setup installer up to 256 MiB.";
const CONFLICT: &str =
    "A different Setup_patched.exe already exists. Move or rename it before trying again.";
const CHECK: &str = "Verification failed. No new installer was saved.";
const WRITE: &str = "Cannot save beside the installer. Check free space and folder permissions.";
pub type Answer<T> = Result<T, String>;

pub fn workers(cpus: usize) -> usize {
    cpus.saturating_sub(1).clamp(1, 8)
}
pub fn cpu_count() -> usize {
    std::thread::available_parallelism().map_or(1, usize::from)
}
fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn read_exact_file(file: &mut File) -> Answer<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take((MAX + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read the whole file.")?;
    if bytes.len() > MAX || bytes.len() < 512 {
        return Err(MISMATCH.into());
    }
    Ok(bytes)
}

pub fn local(path: &Path) -> bool {
    // Reject relative paths, device names, network shares and alternate streams.
    path.is_absolute()
        && matches!(path.components().next(),
        Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        && !path.to_string_lossy().chars().skip(2).any(|c| c == ':')
        && path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
}

fn read(path: &Path) -> Answer<Vec<u8>> {
    if !local(path) {
        return Err("Choose an .exe on a local Windows drive.".into());
    }
    let meta = fs::symlink_metadata(path)
        .map_err(|_| "Cannot access this file. Check its location and try again.")?;
    if !meta.is_file() || meta.len() > MAX as u64 || meta.len() < 512 {
        return Err(MISMATCH.into());
    }
    let mut file =
        File::open(path).map_err(|_| "Cannot open this file. Check read permissions.")?;
    read_exact_file(&mut file)
}

fn original(path: &Path) -> Answer<Vec<u8>> {
    let bytes = read(path)?;
    if path
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(NAME))
        || EXPECTED.contains(&sha(&bytes).as_str())
    {
        return Err("This is a patched copy. Choose your original Setup.exe.".into());
    }
    Ok(bytes)
}
#[derive(serde::Serialize, Debug)]
pub struct FileInfo {
    pub source: PathBuf,
    pub output: PathBuf,
    pub hash: String,
    pub source_hash: String,
    pub format: String,
    pub ready: bool,
    pub created: bool,
}

fn already_there(output: &Path, hash: &str) -> Answer<bool> {
    match fs::symlink_metadata(output) {
        Ok(_) if read(output).is_ok_and(|b| sha(&b) == hash) => Ok(true),
        Ok(_) => Err(CONFLICT.into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(WRITE.into()),
    }
}

pub fn process(source: PathBuf, n: usize, expected_input: Option<String>) -> Answer<FileInfo> {
    let input = original(&source)?;
    let source_hash = sha(&input);
    if expected_input.as_ref().is_some_and(|x| x != &source_hash) {
        return Err("The installer changed. Select it again to review the new file.".into());
    }
    let (bytes, format) = crate::inno_patch::adapt(&input, n)?;
    let hash = sha(&bytes);
    if source_hash == SOURCE && hash != EXPECTED[n - 1] {
        return Err(CHECK.into());
    }
    let output = source.with_file_name(NAME);
    let ready = already_there(&output, &hash)?;
    let mut info = FileInfo {
        source,
        output,
        hash: hash.clone(),
        source_hash,
        format,
        ready,
        created: false,
    };
    if expected_input.is_none() || ready {
        return Ok(info);
    }
    let mut tmp = NamedTempFile::new_in(info.output.parent().ok_or(WRITE)?).map_err(|_| WRITE)?;
    tmp.write_all(&bytes).map_err(|_| WRITE)?;
    tmp.as_file().sync_all().map_err(|_| WRITE)?;
    tmp.rewind().map_err(|_| WRITE)?;
    if sha(&read_exact_file(tmp.as_file_mut())?) != hash {
        return Err(CHECK.into());
    }
    match tmp.persist_noclobber(&info.output) {
        Ok(_) => info.created = true,
        Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
            return Err(CONFLICT.into())
        }
        Err(_) => return Err(WRITE.into()),
    }
    if !already_there(&info.output, &hash)? {
        return Err("The saved copy could not be verified.".into());
    }
    info.ready = true;
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds() {
        for (cpus, count) in [
            (0, 1),
            (1, 1),
            (2, 1),
            (4, 3),
            (8, 7),
            (9, 8),
            (16, 8),
            (32, 8),
            (128, 8),
        ] {
            assert_eq!(workers(cpus), count);
        }
    }

    #[test]
    fn input_boundaries() {
        for p in [
            r"\\share\folder\file.exe",
            r"C:\abc.exe:foo.exe",
            r"file.exe",
            r"\\.\NUL",
            r"C:\x.txt",
        ] {
            assert!(!local(Path::new(p)));
        }
        assert!(local(Path::new(r"C:\A [test]\user's Setup.EXE")));
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("Other.exe");
        fs::write(&p, b"not setup").unwrap();
        assert!(process(p.clone(), 8, Some(String::new())).is_err());
        fs::write(&p, vec![0; 8192]).unwrap();
        assert!(process(p, 8, None).is_err());
        assert!(!d.path().join(NAME).exists());
    }

    #[test]
    #[ignore = "set AFR_TEST_SOURCE to the supported original"]
    fn all_outputs() {
        let path = PathBuf::from(std::env::var_os("AFR_TEST_SOURCE").unwrap());
        let original = original(&path).unwrap();
        let temp = tempfile::tempdir().unwrap();
        for n in 1..=8 {
            let dir = temp.path().join(format!("PC {n}'s [copy] \u{2605}"));
            fs::create_dir(&dir).unwrap();
            let input = dir.join("Setup.exe");
            fs::write(&input, &original).unwrap();
            let check = process(input.clone(), n, None).unwrap();
            assert!(!check.output.exists());
            let saved = process(input.clone(), n, Some(check.source_hash.clone())).unwrap();
            assert!(saved.created && saved.ready);
            let bytes = fs::read(&saved.output).unwrap();
            assert_eq!(sha(&bytes), EXPECTED[n - 1]);
            assert_eq!(fs::read(&input).unwrap(), original);
            let again = process(input.clone(), n, Some(check.source_hash.clone())).unwrap();
            assert!(again.ready && !again.created);
            assert!(process(saved.output.clone(), n, None).is_err());

            fs::write(&saved.output, b"leave me").unwrap();
            assert!(process(input, n, Some(check.source_hash.clone())).is_err());
            assert_eq!(fs::read(saved.output).unwrap(), b"leave me");
        }
    }
}
