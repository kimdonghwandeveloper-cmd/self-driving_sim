//! 사용자가 요청한 Geofabrik 전국 원본만 검증 후 불변 세대로 보관한다.
//! MD5는 제공 체크섬 대조용이고 SHA-256은 세대 식별용이다. 자동 갱신은 하지 않는다.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use md5::Md5;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{map_fetch::USER_AGENT, pbf_extract};

/// 다운로드하는 공식 원본 주소. CLI에서 임의 주소로 바꾸지 않는다.
pub const SOURCE_URL: &str = "https://download.geofabrik.de/asia/south-korea-latest.osm.pbf";
/// 세대 안 원본 파일 이름.
pub const PBF_FILE: &str = "south-korea-latest.osm.pbf";
/// 기본 원본 보관 위치.
pub const CACHE_DIR: &str = "cache/pbf";

/// 다운로드·보관의 임시 운영값.
pub struct FetchSettings {
    /// 원본 세대들을 둘 폴더.
    pub out: PathBuf,
    /// 성공한 현재 세대를 포함해 보관할 세대 수(최소 1).
    pub keep_generations: usize,
    /// 원본 크기 상한(바이트).
    pub max_bytes: u64,
    /// HTTP 요청 하나의 전체 제한 시간.
    pub timeout: Duration,
}

impl Default for FetchSettings {
    /// 기본 캐시, 두 세대, 2 GiB, 30분 제한을 사용한다(임시값).
    fn default() -> Self {
        Self {
            out: CACHE_DIR.into(),
            keep_generations: 2,
            max_bytes: 2 * 1024 * 1024 * 1024,
            timeout: Duration::from_secs(1800),
        }
    }
}

/// 원본과 함께 게시하는 무결성·출처 기록. 실행 시각은 세대 식별에 쓰지 않는다.
#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct SourceMeta {
    pub format: String,
    pub source: String,
    pub replication_timestamp: i64,
    pub bytes: u64,
    pub md5: String,
    pub sha256: String,
}

/// 게시된 세대와 보관 정리 결과. 정리 실패는 게시 성공과 구분해 알린다.
pub struct FetchResult {
    pub generation: PathBuf,
    pub meta: SourceMeta,
    pub warnings: Vec<String>,
}

/// HTTP 또는 로컬 시험 전송의 응답. 전송 완료 크기를 반드시 대조한다.
struct Reply {
    length: u64,
    reader: Box<dyn Read + Send>,
}

/// 공식 HTTPS 원본과 제공 MD5를 받아 검증하고 세대 폴더를 원자 게시한다.
pub fn fetch(settings: &FetchSettings) -> Result<FetchResult, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(settings.timeout))
        .timeout_per_read(Some(Duration::from_secs(60)))
        .build()
        .into();
    fetch_with(settings, |url| http_get(&agent, url))
}

/// HTTP 응답 상태·크기 머리부를 검사하고 메모리 적재 없이 본문 읽기를 넘긴다.
fn http_get(agent: &ureq::Agent, url: &str) -> Result<Reply, String> {
    let response = agent
        .get(url)
        .header("User-Agent", USER_AGENT)
        .header("Accept-Encoding", "identity")
        .header("Connection", "close")
        .call()
        .map_err(|error| format!("PBF HTTP request failed: {error}"))?;
    if response.status().as_u16() != 200 {
        return Err(format!("PBF HTTP status: {}", response.status()));
    }
    let length = response
        .headers()
        .get("content-length")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .ok_or("PBF response has no valid Content-Length")?;
    Ok(Reply {
        length,
        reader: Box::new(response.into_body().into_reader()),
    })
}

/// 배타적 잠금 파일과 임시 폴더를 소유한다. 반환 시 이번 실행의 자원만 지운다.
struct FetchGuard {
    lock: PathBuf,
    handle: Option<File>,
    stage: PathBuf,
}

impl Drop for FetchGuard {
    /// 생성에 성공해 소유한 임시 폴더·잠금만 정리하며 기존 세대는 건드리지 않는다.
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.stage);
        drop(self.handle.take());
        let _ = fs::remove_file(&self.lock);
    }
}

/// 전송 수단을 주입해 크기·체크섬·PBF 검증과 실패 시 보존을 오프라인 시험한다.
fn fetch_with(
    settings: &FetchSettings,
    mut get: impl FnMut(&str) -> Result<Reply, String>,
) -> Result<FetchResult, String> {
    if settings.keep_generations == 0 || settings.max_bytes == 0 {
        return Err("PBF retention and byte limit must be positive".into());
    }
    fs::create_dir_all(&settings.out).map_err(|error| error.to_string())?;
    let root = fs::canonicalize(&settings.out).map_err(|error| error.to_string())?;
    let lock = root.join(".fetch.lock");
    let handle = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lock)
        .map_err(|error| format!("PBF cache is locked ({}): {error}", lock.display()))?;
    let stage = root.join(".download.part");
    if let Err(error) = fs::create_dir(&stage) {
        drop(handle);
        let _ = fs::remove_file(&lock);
        return Err(format!("PBF staging folder cannot be created: {error}"));
    }
    let _guard = FetchGuard {
        lock,
        handle: Some(handle),
        stage: stage.clone(),
    };
    let checksum_reply = get(&format!("{SOURCE_URL}.md5"))?;
    let checksum_path = stage.join("source.md5.part");
    download(checksum_reply, &checksum_path, 4096)?;
    let checksum = parse_md5(&fs::read_to_string(&checksum_path).map_err(|e| e.to_string())?)?;
    let pbf_path = stage.join("source.pbf.part");
    let reply = get(SOURCE_URL)?;
    let bytes = download(reply, &pbf_path, settings.max_bytes)?;
    let (md5, sha256) = hashes(&pbf_path)?;
    if md5 != checksum {
        return Err(format!(
            "PBF MD5 mismatch: expected {checksum}, received {md5}"
        ));
    }
    let header = pbf_extract::scan(
        File::open(&pbf_path).map_err(|e| e.to_string())?,
        |_| Ok(()),
    )?;
    let timestamp = header
        .replication_timestamp
        .filter(|time| *time > 0)
        .ok_or("PBF header has no positive replication timestamp; generation cannot be named")?;
    let meta = SourceMeta {
        format: "geofabrik-pbf-source-v1".into(),
        source: SOURCE_URL.into(),
        replication_timestamp: timestamp,
        bytes,
        md5,
        sha256,
    };
    let generation = root.join(generation_name(&meta));
    if generation.exists() {
        let existing = read_meta(&generation)?;
        if existing != meta
            || hashes(&generation.join(PBF_FILE))? != (meta.md5.clone(), meta.sha256.clone())
        {
            return Err("PBF generation already exists with different or damaged content".into());
        }
    } else {
        fs::rename(&pbf_path, stage.join(PBF_FILE)).map_err(|e| e.to_string())?;
        fs::rename(&checksum_path, stage.join("source.md5")).map_err(|e| e.to_string())?;
        let mut record = File::create(stage.join("meta.toml")).map_err(|e| e.to_string())?;
        record
            .write_all(
                toml::to_string(&meta)
                    .map_err(|e| e.to_string())?
                    .as_bytes(),
            )
            .map_err(|e| e.to_string())?;
        record.sync_all().map_err(|e| e.to_string())?;
        drop(record);
        fs::rename(&stage, &generation).map_err(|error| format!("PBF publish failed: {error}"))?;
    }
    let warnings = prune(&root, &generation, settings.keep_generations);
    Ok(FetchResult {
        generation,
        meta,
        warnings,
    })
}

/// 응답을 작은 버퍼로 `.part`에 쓰고 Content-Length와 크기 상한을 대조한다.
fn download(mut reply: Reply, path: &Path, limit: u64) -> Result<u64, String> {
    if reply.length == 0 || reply.length > limit {
        return Err(format!(
            "PBF response size {} exceeds allowed range 1..={limit}",
            reply.length
        ));
    }
    let mut output = File::create(path).map_err(|error| error.to_string())?;
    let copied = std::io::copy(
        &mut reply.reader.by_ref().take(reply.length.saturating_add(1)),
        &mut output,
    )
    .map_err(|error| format!("PBF transfer failed: {error}"))?;
    if copied != reply.length {
        return Err(format!(
            "PBF transfer size mismatch: expected {}, received {copied}",
            reply.length
        ));
    }
    output.sync_all().map_err(|error| error.to_string())?;
    Ok(copied)
}

/// 제공 MD5의 32자리 해시와 선택적 원본 파일 이름을 엄격히 읽는다.
fn parse_md5(text: &str) -> Result<String, String> {
    let fields: Vec<_> = text.split_whitespace().collect();
    let valid = matches!(fields.len(), 1 | 2)
        && fields[0].len() == 32
        && fields[0].bytes().all(|byte| byte.is_ascii_hexdigit())
        && (fields.len() == 1 || fields[1].trim_start_matches('*') == PBF_FILE);
    if !valid {
        return Err("Geofabrik MD5 response has invalid checksum or file name".into());
    }
    Ok(fields[0].to_ascii_lowercase())
}

/// MD5와 SHA-256을 한 번의 순차 읽기로 계산한다.
fn hashes(path: &Path) -> Result<(String, String), String> {
    let mut input = File::open(path).map_err(|e| e.to_string())?;
    let mut md5 = Md5::new();
    let mut sha256 = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        let count = input.read(&mut buffer).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        md5.update(&buffer[..count]);
        sha256.update(&buffer[..count]);
    }
    Ok((hex(&md5.finalize()), hex(&sha256.finalize())))
}

/// 해시 바이트를 고정 두 자리 소문자 16진수로 바꾼다.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// 검증한 머리부 시각과 원본 해시로 재현 가능한 세대 이름을 만든다.
fn generation_name(meta: &SourceMeta) -> String {
    format!("{}-{}", meta.replication_timestamp, &meta.sha256[..16])
}

/// 알려진 형식의 원본 세대만 읽고 링크·이름 불일치·잘못된 해시를 거부한다.
fn read_meta(dir: &Path) -> Result<SourceMeta, String> {
    for path in [dir.to_owned(), dir.join("meta.toml"), dir.join(PBF_FILE)] {
        let info = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if info.file_type().is_symlink() {
            return Err("PBF generation contains a link".into());
        }
    }
    let meta: SourceMeta =
        toml::from_str(&fs::read_to_string(dir.join("meta.toml")).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    if meta.format != "geofabrik-pbf-source-v1"
        || meta.source != SOURCE_URL
        || meta.sha256.len() != 64
        || !meta.sha256.bytes().all(|b| b.is_ascii_hexdigit())
        || dir.file_name().and_then(|s| s.to_str()) != Some(generation_name(&meta).as_str())
    {
        return Err("PBF generation metadata does not match its folder".into());
    }
    Ok(meta)
}

/// 성공 후 현재 세대와 시각이 가장 최근인 이전 세대들을 보관한다. 무관한 폴더는 지우지 않는다.
fn prune(root: &Path, current: &Path, keep: usize) -> Vec<String> {
    let mut warnings = Vec::new();
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) => return vec![format!("PBF retention scan failed: {error}")],
    };
    let mut generations: Vec<_> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            if path == current {
                return None;
            }
            read_meta(&path)
                .ok()
                .map(|meta| (meta.replication_timestamp, path))
        })
        .collect();
    generations.sort_by(|a, b| b.cmp(a));
    for (_, path) in generations.into_iter().skip(keep - 1) {
        // 정규화한 캐시의 직접 자식이며 링크가 아닌 세대만 재귀 삭제한다.
        match fs::canonicalize(&path) {
            Ok(resolved) if resolved.parent() == Some(root) && resolved == path => {
                if let Err(error) = fs::remove_dir_all(&resolved) {
                    warnings.push(format!(
                        "PBF retention failed for {}: {error}",
                        path.display()
                    ));
                }
            }
            _ => warnings.push(format!(
                "PBF retention refused unsafe path: {}",
                path.display()
            )),
        }
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::pbf_fixture::Fixture;
    use std::io::{self, Cursor};
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    #[test]
    /// 실제 HTTP 전송은 로컬 서버만 사용해 요청 머리부·상태·크기·중간 잘림을 확인한다.
    fn http_transport_checks_response_and_streams_body() {
        use std::net::TcpListener;
        for (response, expected) in [
            (
                "HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\nabc",
                "ok",
            ),
            (
                "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nabc",
                "short",
            ),
            ("HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nabc", "length"),
            (
                "HTTP/1.1 206 Partial Content\r\nContent-Length: 3\r\nConnection: close\r\n\r\nabc",
                "status",
            ),
            (
                "HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                "status",
            ),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            let worker = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut request = Vec::new();
                let mut byte = [0];
                while !request.ends_with(b"\r\n\r\n") {
                    stream.read_exact(&mut byte).unwrap();
                    request.push(byte[0]);
                }
                stream.write_all(response.as_bytes()).unwrap();
                String::from_utf8(request).unwrap().to_ascii_lowercase()
            });
            let agent: ureq::Agent = ureq::Agent::config_builder()
                .proxy(None)
                .timeout_global(Some(Duration::from_secs(5)))
                .build()
                .into();
            let result = http_get(&agent, &format!("http://{address}/source"));
            let request = worker.join().unwrap();
            assert!(request.contains(&format!("user-agent: {USER_AGENT}")));
            assert!(request.contains("accept-encoding: identity"));
            assert!(request.contains("connection: close"));
            match expected {
                "ok" | "short" => {
                    let cache = Cache::new();
                    let path = cache.0.join("test.part");
                    let downloaded = download(result.unwrap(), &path, 100);
                    if expected == "ok" {
                        assert_eq!(downloaded.unwrap(), 3);
                        assert_eq!(fs::read(path).unwrap(), b"abc");
                    } else {
                        assert!(downloaded.is_err());
                    }
                }
                "length" => assert!(result.err().unwrap().contains("Content-Length")),
                _ => assert!(result.is_err()),
            }
        }
    }

    struct Cache(PathBuf);

    impl Cache {
        /// 병렬 시험마다 충돌하지 않는 전용 임시 캐시를 만든다.
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "sim-pbf-source-{}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(fs::canonicalize(path).unwrap())
        }

        /// 실제 다운로드 없이 시험 전용 캐시 설정을 제공한다.
        fn settings(&self) -> FetchSettings {
            FetchSettings {
                out: self.0.clone(),
                ..FetchSettings::default()
            }
        }
    }

    impl Drop for Cache {
        /// 삭제 대상이 임시 폴더의 전용 직접 자식인지 확인한 뒤 시험 파일만 지운다.
        fn drop(&mut self) {
            let temp = fs::canonicalize(std::env::temp_dir()).unwrap();
            let path = fs::canonicalize(&self.0).unwrap();
            assert_eq!(path.parent(), Some(temp.as_path()));
            assert!(
                path.file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .starts_with("sim-pbf-source-")
            );
            fs::remove_dir_all(path).unwrap();
        }
    }

    /// 머리부 복제 시각을 가진 작은 독립 PBF fixture를 만든다.
    fn pbf(timestamp: i64) -> Vec<u8> {
        Fixture {
            replication: Some((timestamp, 1)),
            nodes: vec![(1, 0.0, 0.0, None)],
            ..Fixture::default()
        }
        .to_pbf()
    }

    /// 로컬 메모리 전송으로 공식 체크섬 파일과 원본 응답을 흉내 낸다.
    fn receive(settings: &FetchSettings, bytes: &[u8]) -> Result<FetchResult, String> {
        let checksum = format!("{}  {PBF_FILE}\n", hex(&Md5::digest(bytes)));
        fetch_with(settings, |url| {
            let body = if url.ends_with(".md5") {
                checksum.as_bytes()
            } else {
                bytes
            };
            Ok(Reply {
                length: body.len() as u64,
                reader: Box::new(Cursor::new(body.to_vec())),
            })
        })
    }

    /// 실패 뒤 기존 원본 바이트가 보존되고 임시 전송·잠금이 제거되는지 확인한다.
    fn assert_preserved(cache: &Cache, original: &FetchResult, bytes: &[u8]) {
        assert_eq!(fs::read(original.generation.join(PBF_FILE)).unwrap(), bytes);
        assert!(!cache.0.join(".download.part").exists());
        assert!(!cache.0.join(".fetch.lock").exists());
    }

    #[test]
    /// 같은 원본을 두 번 받아도 한 세대를 재사용하며 MD5·SHA-256 기록을 보존한다.
    fn repeated_source_is_one_verified_generation() {
        let cache = Cache::new();
        let bytes = pbf(1_700_000_000);
        let first = receive(&cache.settings(), &bytes).unwrap();
        let second = receive(&cache.settings(), &bytes).unwrap();
        assert_eq!(first.generation, second.generation);
        assert_eq!(first.meta, read_meta(&first.generation).unwrap());
        assert_eq!(first.meta.sha256, hex(&Sha256::digest(&bytes)));
        assert_eq!(first.meta.bytes, bytes.len() as u64);
        assert!(first.warnings.is_empty());
        assert_eq!(fs::read_dir(&cache.0).unwrap().count(), 1);
        assert_preserved(&cache, &first, &bytes);
    }

    #[test]
    /// 잘림·초과 길이·체크섬 불일치·머리부 없음·전송 실패 시 기존 세대를 보존한다.
    fn rejected_transfers_preserve_previous_generation() {
        let cache = Cache::new();
        let bytes = pbf(1_700_000_000);
        let original = receive(&cache.settings(), &bytes).unwrap();
        let checksum = hex(&Md5::digest(&bytes));
        for case in [
            "short",
            "long",
            "checksum",
            "header",
            "interrupted",
            "oversize",
        ] {
            let error = fetch_with(&cache.settings(), |url| {
                if url.ends_with(".md5") {
                    let checksum = if case == "checksum" {
                        "0".repeat(32)
                    } else if case == "header" {
                        hex(&Md5::digest(b"not a pbf"))
                    } else {
                        checksum.clone()
                    };
                    return Ok(Reply {
                        length: checksum.len() as u64,
                        reader: Box::new(Cursor::new(checksum.into_bytes())),
                    });
                }
                let length = match case {
                    "short" => bytes.len() as u64 + 1,
                    "long" => bytes.len() as u64 - 1,
                    "oversize" => u64::MAX,
                    "header" => 9,
                    _ => bytes.len() as u64,
                };
                let reader: Box<dyn Read + Send> = match case {
                    "interrupted" => Box::new(Cursor::new(bytes[..8].to_vec()).chain(Broken)),
                    "header" => Box::new(Cursor::new(b"not a pbf".to_vec())),
                    _ => Box::new(Cursor::new(bytes.clone())),
                };
                Ok(Reply { length, reader })
            })
            .err()
            .unwrap();
            let expected = match case {
                "short" | "long" => "size mismatch",
                "checksum" => "MD5 mismatch",
                "header" => "PBF",
                "interrupted" => "transfer failed",
                "oversize" => "allowed range",
                _ => unreachable!(),
            };
            assert!(error.contains(expected), "{case}: {error}");
            assert_preserved(&cache, &original, &bytes);
        }
    }

    struct Broken;

    impl Read for Broken {
        /// 응답 중간의 연결 실패를 재현한다.
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::new(
                io::ErrorKind::ConnectionReset,
                "test disconnect",
            ))
        }
    }

    #[test]
    /// MD5가 맞아도 복제 시각 없는 머리부와 손상된 PBF 본문은 게시하지 않는다.
    fn invalid_pbf_and_missing_timestamp_are_not_published() {
        let cache = Cache::new();
        let bytes = pbf(1_700_000_000);
        let original = receive(&cache.settings(), &bytes).unwrap();
        let missing_time = Fixture::default().to_pbf();
        assert!(
            receive(&cache.settings(), &missing_time)
                .err()
                .unwrap()
                .contains("timestamp")
        );
        let mut truncated = pbf(1_700_000_001);
        truncated.truncate(truncated.len() - 5);
        assert!(receive(&cache.settings(), &truncated).is_err());
        assert_preserved(&cache, &original, &bytes);
    }

    #[test]
    /// 보관 개수는 성공 뒤에만 적용하고 현재 세대와 최신 이전 세대를 남긴다.
    fn retention_only_prunes_managed_generations_after_success() {
        let cache = Cache::new();
        let first = receive(&cache.settings(), &pbf(10)).unwrap();
        let second = receive(&cache.settings(), &pbf(20)).unwrap();
        fs::create_dir(cache.0.join("personal-files")).unwrap();
        fs::write(cache.0.join("personal-files/keep.txt"), "keep").unwrap();
        assert!(receive(&cache.settings(), b"invalid").is_err());
        assert!(first.generation.exists());
        assert!(second.generation.exists());
        let third = receive(&cache.settings(), &pbf(30)).unwrap();
        assert!(!first.generation.exists());
        assert!(second.generation.exists());
        assert!(third.generation.exists());
        assert!(cache.0.join("personal-files/keep.txt").exists());
        let old = receive(&cache.settings(), &pbf(5)).unwrap();
        assert!(old.generation.exists());
        assert!(third.generation.exists());
        assert!(!second.generation.exists());
    }

    #[test]
    /// 기존 세대의 손상은 재다운로드로 묵인하거나 덮어쓰지 않는다.
    fn existing_damaged_generation_is_refused() {
        let cache = Cache::new();
        let bytes = pbf(10);
        let result = receive(&cache.settings(), &bytes).unwrap();
        fs::write(result.generation.join(PBF_FILE), "damaged").unwrap();
        assert!(
            receive(&cache.settings(), &bytes)
                .err()
                .unwrap()
                .contains("damaged")
        );
        assert_eq!(
            fs::read(result.generation.join(PBF_FILE)).unwrap(),
            b"damaged"
        );
    }

    #[test]
    /// 잠긴 캐시와 이전 실행의 임시 폴더를 소유권 없이 제거하지 않는다.
    fn lock_and_stale_stage_are_preserved() {
        let cache = Cache::new();
        fs::write(cache.0.join(".fetch.lock"), "owner").unwrap();
        assert!(
            receive(&cache.settings(), &pbf(10))
                .err()
                .unwrap()
                .contains("locked")
        );
        assert_eq!(fs::read(cache.0.join(".fetch.lock")).unwrap(), b"owner");
        fs::remove_file(cache.0.join(".fetch.lock")).unwrap();
        fs::create_dir(cache.0.join(".download.part")).unwrap();
        fs::write(cache.0.join(".download.part/keep"), "partial").unwrap();
        assert!(receive(&cache.settings(), &pbf(10)).is_err());
        assert!(cache.0.join(".download.part/keep").exists());
        assert!(!cache.0.join(".fetch.lock").exists());
    }

    #[test]
    /// 제공 MD5 문법·파일명 검증과 잘못된 보관 설정 거부를 고정한다.
    fn checksum_and_settings_validation() {
        let md5 = "900150983cd24fb0d6963f7d28e17f72";
        assert_eq!(hex(&Md5::digest(b"abc")), md5);
        assert_eq!(
            parse_md5(&format!("{} *{PBF_FILE}\n", md5.to_uppercase())).unwrap(),
            md5
        );
        for text in [
            "",
            "xyz",
            &format!("{md5} other.pbf"),
            &format!("{md5}\n{md5}"),
        ] {
            assert!(parse_md5(text).is_err(), "{text}");
        }
        let cache = Cache::new();
        let settings = FetchSettings {
            keep_generations: 0,
            ..cache.settings()
        };
        assert!(
            receive(&settings, &pbf(10))
                .err()
                .unwrap()
                .contains("positive")
        );
        assert_eq!(fs::read_dir(&cache.0).unwrap().count(), 0);
    }
}
