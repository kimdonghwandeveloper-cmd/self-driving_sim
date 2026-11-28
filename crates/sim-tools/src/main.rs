//! 창 없는 개발 명령(GD-5에서 Bevy 실행 파일로부터 옮김). 네트워크는 명시적인 받기 명령만 쓴다.
//!
//! - `--fetch-map <남,서,북,동>`: Overpass에서 지도 그래프를 받아 `cache/maps/`에 저장하고 끝낸다
//!   (Phase 4-4 개발용). `--offline`을 함께 주면 네트워크를 쓰지 않고 캐시만 확인한다.
//! - `--fetch-korea-pbf [--out <폴더>] [--keep-generations <수>]`: 공식 전국 PBF와 제공 MD5를 받아
//!   전송 크기·체크섬·PBF 파싱을 검증한 뒤 `cache/pbf/`에 원본 세대로 보관한다. 자동 갱신은 하지 않는다.
//! - `--extract-pbf <PBF 파일> --bbox <남,서,북,동> [--margin <m>]`: 로컬 Geofabrik PBF에서 지역 도로를
//!   추출해 `cache/extracts/`에 새 세대로 저장하고, 단계별 시간·최대 메모리를 출력한다(Phase 4-5G, 네트워크 없음).
//! - `--audit-extract <세대 폴더> --pbf <PBF 파일>`: 세대 폴더를 원본 PBF와 보존 규칙으로 전수 대조한다.
//! - `--compare-overpass <Overpass 스냅샷> --extract <세대 폴더> --pbf <PBF 파일> [--pick-points ...]`: 날짜가 다른
//!   기존 Overpass 자료와의 차이를 분류해 출력한다(설명되지 않은 차이는 데이터 동등성 미확인).
//! - `--check-result <결과 JSON>`: 시나리오 결과 파일(Phase 5-5)의 시나리오 내용과 입력 열을 `config/vehicle.toml`로
//!   다시 돌려 같은 결과·사건 기록이 나오는지 확인한다. 같으면 성공 종료, 다르면 처음 다른 곳을 출력하고 오류 종료.
//!
//! - `--build-korea-data <PBF 파일> [--out <폴더>] [--clip <남,서,북,동>]`: 전국 PBF를 전국 지도 자료(`data/korea/`)로
//!   바꾸고 개수·크기·시간을 출력한다(PLAN 4-11, 네트워크 없음). `--clip`은 시험 자료용으로 범위만 넣는다.
//! - `--osm-anchors <위도,경도;...> [--radius <m>]`: 전국 지도 자료에서 확인 좌표 주변 도로의 OSM way·node ID,
//!   인접 노드 쌍, 거리, 허용 도로 묶음 번호를 출력한다(PLAN 4-11a 보정 조사표 2절, 파일을 쓰지 않음).
//! - `--measure-grade <경로 TOML>... [--cache <고도 캐시>] [--csv-dir <폴더>]`: 저장 경로의 주행 경사를 현재 방식·평활화·
//!   횡방향 중앙값 조합으로 측정해 최대·상위 1%·상한 초과 비율과 원인 진단, 끝점 고정·15% 상한·3 m 변경 한도
//!   판정을 출력한다(경사 보정 1단계, 네트워크 없음).
//! - `--sample-grade <목록> --out <폴더> [--cache <고도 캐시>] [--regions <폴더>] [--csv-dir <폴더>]`: 목록의 중심
//!   좌표·방위각·거리로 전국 지도 자료에서 표본 경로를 만들어 저장하고 같은 측정을 한다. 고도 타일은 받는다(네트워크).
//!
//! 상대 경로(`cache/`, `config/`, `data/`)는 실행한 폴더 기준이므로 저장소 최상위에서 실행한다.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use sim_core::config::{VEHICLE_CONFIG_PATH, VehicleConfig, parse_vehicle_config, read_config};
use sim_core::scenario::result::replay_check;
use sim_core::world::map::LatLon;
use sim_core::world::map_fetch::{self, Bbox, FetchJob, FetchPolicy, FetchSettings};
use sim_core::world::{CourseDef, CourseId, map};
use sim_core::world::{
    anchor_probe, korea_data, osm_graph, pbf_audit, pbf_compare, pbf_extract, route_plan,
};

/// 명령줄 인자를 읽어 개발 명령 하나를 실행한다. 명령이 없거나 인자가 모자라면 사용법을 출력하고 오류 종료한다.
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|argument| argument == "--fetch-korea-pbf") {
        return fetch_korea_pbf_command(&args[1..]);
    }
    let value_after = |flag: &str| {
        args.iter()
            .position(|argument| argument == flag)
            .and_then(|index| args.get(index + 1))
    };
    if args.iter().any(|argument| argument == "--sample-grade") {
        return sample_grade_command(&args[1..]);
    }
    if args.iter().any(|argument| argument == "--measure-grade") {
        return measure_grade_command(&args[1..]);
    }
    if args.iter().any(|argument| argument == "--audit-korea-data") {
        return match (
            value_after("--audit-korea-data"),
            value_after("--pbf"),
            value_after("--bbox"),
        ) {
            (Some(data), Some(pbf), Some(bbox)) => audit_korea_data_command(data, pbf, bbox),
            _ => {
                eprintln!(
                    "--audit-korea-data needs <folder> --pbf <file> --bbox south,west,north,east"
                );
                ExitCode::FAILURE
            }
        };
    }
    if args.iter().any(|argument| argument == "--fetch-map") {
        let offline = args.iter().any(|argument| argument == "--offline");
        return match value_after("--fetch-map") {
            Some(bbox) => fetch_map_command(bbox, offline),
            None => {
                eprintln!("--fetch-map needs a bbox: south,west,north,east");
                ExitCode::FAILURE
            }
        };
    }
    if args.iter().any(|argument| argument == "--extract-pbf") {
        return match (value_after("--extract-pbf"), value_after("--bbox")) {
            (Some(pbf), Some(bbox)) => extract_pbf_command(pbf, bbox, value_after("--margin")),
            _ => {
                eprintln!("--extract-pbf needs a PBF file and --bbox south,west,north,east");
                ExitCode::FAILURE
            }
        };
    }
    if args.iter().any(|argument| argument == "--audit-extract") {
        return match (value_after("--audit-extract"), value_after("--pbf")) {
            (Some(dir), Some(pbf)) => audit_extract_command(dir, pbf),
            _ => {
                eprintln!("--audit-extract needs a generation folder and --pbf <file>");
                ExitCode::FAILURE
            }
        };
    }
    if args.iter().any(|argument| argument == "--compare-overpass") {
        return match (
            value_after("--compare-overpass"),
            value_after("--extract"),
            value_after("--pbf"),
        ) {
            (Some(old), Some(dir), Some(pbf)) => {
                compare_overpass_command(old, dir, pbf, value_after("--pick-points"))
            }
            _ => {
                eprintln!(
                    "--compare-overpass needs <overpass graph> --extract <folder> --pbf <file>"
                );
                ExitCode::FAILURE
            }
        };
    }
    if args.iter().any(|argument| argument == "--korea-region") {
        return match value_after("--korea-region") {
            Some(center) => korea_region_command(center),
            None => {
                eprintln!("--korea-region needs <lat,lon>");
                ExitCode::FAILURE
            }
        };
    }
    if args.iter().any(|argument| argument == "--osm-anchors") {
        return match value_after("--osm-anchors") {
            Some(points) => osm_anchors_command(points, value_after("--radius")),
            None => {
                eprintln!("--osm-anchors needs <lat,lon[;lat,lon...]>");
                ExitCode::FAILURE
            }
        };
    }
    if args.iter().any(|argument| argument == "--build-korea-data") {
        return match value_after("--build-korea-data") {
            Some(pbf) => build_korea_data_command(pbf, value_after("--out"), value_after("--clip")),
            None => {
                eprintln!("--build-korea-data needs a PBF file");
                ExitCode::FAILURE
            }
        };
    }
    if args.iter().any(|argument| argument == "--check-result") {
        return match value_after("--check-result") {
            Some(file) => check_result_command(file),
            None => {
                eprintln!("--check-result needs a scenario result JSON file");
                ExitCode::FAILURE
            }
        };
    }
    if args
        .iter()
        .any(|argument| argument == "--validate-map" || argument == "validate-map")
    {
        let file = value_after("--validate-map").or_else(|| value_after("validate-map"));
        return match file {
            Some(file) => validate_map_command(file),
            None => {
                eprintln!("--validate-map needs a map course TOML file");
                ExitCode::FAILURE
            }
        };
    }
    eprintln!("{USAGE}");
    ExitCode::FAILURE
}

/// 전국 팩의 원본 일치·표본 도로 태그·건물 윤곽을 감사하고 JSON 결과를 출력한다.
fn audit_korea_data_command(directory: &str, pbf: &str, bbox: &str) -> ExitCode {
    let result = Bbox::parse(bbox).and_then(|bbox| {
        sim_core::world::korea_audit::audit_file(Path::new(pbf), Path::new(directory), &bbox)
    });
    match result {
        Ok(report) => {
            println!(
                "{}",
                serde_json::to_string_pretty(&report).expect("audit report serializes")
            );
            if report.problem_count == 0 {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(error) => {
            eprintln!("korea data audit failed: {error}");
            ExitCode::FAILURE
        }
    }
}

/// 전국 원본 받기 옵션만 엄격히 읽고 잘못된 입력은 네트워크 요청 전에 거부한다.
fn pbf_fetch_settings(
    args: &[String],
) -> Result<sim_core::world::pbf_source::FetchSettings, String> {
    use sim_core::world::pbf_source::FetchSettings;
    let mut settings = FetchSettings::default();
    let mut out_seen = false;
    let mut keep_seen = false;
    let mut command_seen = false;
    let mut args = args.iter();
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--fetch-korea-pbf" if !command_seen => command_seen = true,
            "--out" if !out_seen => {
                let path = args
                    .next()
                    .filter(|path| !path.is_empty() && !path.starts_with("--"))
                    .ok_or("--out needs a folder")?;
                settings.out = path.into();
                out_seen = true;
            }
            "--keep-generations" if !keep_seen => {
                settings.keep_generations = args
                    .next()
                    .and_then(|text| text.parse::<usize>().ok())
                    .filter(|count| *count > 0)
                    .ok_or("--keep-generations needs a positive integer")?;
                keep_seen = true;
            }
            _ => return Err(format!("unknown or duplicate PBF fetch option: {argument}")),
        }
    }
    if !command_seen {
        return Err("--fetch-korea-pbf is required".into());
    }
    Ok(settings)
}

/// 사용자가 명시한 전국 원본 받기를 실행하고 검증된 세대와 보관 경고를 출력한다.
fn fetch_korea_pbf_command(args: &[String]) -> ExitCode {
    let result =
        pbf_fetch_settings(args).and_then(|settings| sim_core::world::pbf_source::fetch(&settings));
    match result {
        Ok(result) => {
            println!("검증한 Geofabrik 원본: {}", result.generation.display());
            println!(
                "자료 시각(Unix 초): {}, 크기: {} bytes",
                result.meta.replication_timestamp, result.meta.bytes
            );
            println!("MD5: {}\nSHA-256: {}", result.meta.md5, result.meta.sha256);
            for warning in result.warnings {
                eprintln!("보관 경고: {warning}");
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("전국 원본 받기 실패: {error}");
            ExitCode::FAILURE
        }
    }
}

/// OSM 지도·저장 경로의 코스 형상 유효성을 오프라인으로 검증하고 요약을 출력한다.
fn validate_map_command(file: &str) -> ExitCode {
    let path = Path::new(file);
    let started = std::time::Instant::now();
    match sim_core::world::map::load_map_course(path) {
        Ok(course) => {
            let elapsed = started.elapsed().as_secs_f64();
            println!("지도 코스 유효성 검증 성공: {}", path.display());
            println!("  코스 이름: {}", course.name);
            println!("  도로 면(Strip): {}개", course.strips.len());
            println!("  충돌체(Collider): {}개", course.colliders.len());
            println!("  검증 소요 시간: {:.3}s", elapsed);
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("지도 코스 검증 실패: {}", path.display());
            eprintln!("  사유: {error}");
            ExitCode::FAILURE
        }
    }
}

/// 결과 파일을 다시 돌려 같은 결과·사건 기록이 나오는지 확인하고 출력한다(Phase 5-5).
fn check_result_command(file: &str) -> ExitCode {
    let json = match std::fs::read_to_string(file) {
        Ok(json) => json,
        Err(error) => {
            eprintln!("cannot read {file}: {error}");
            return ExitCode::FAILURE;
        }
    };
    let config = match read_config(Path::new(VEHICLE_CONFIG_PATH), parse_vehicle_config) {
        Ok(Some(config)) => config,
        Ok(None) => {
            eprintln!("{VEHICLE_CONFIG_PATH} not found; using defaults");
            VehicleConfig::default()
        }
        Err(error) => {
            eprintln!("{VEHICLE_CONFIG_PATH}: {error}");
            return ExitCode::FAILURE;
        }
    };
    match replay_check(&json, build_course, &config) {
        Ok(report) if report.matches => {
            println!("replay matches: outcome {}", report.outcome);
            ExitCode::SUCCESS
        }
        Ok(report) => {
            println!(
                "replay differs (outcome {}): {}",
                report.outcome,
                report.difference.unwrap_or_default()
            );
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("cannot replay {file}: {error}");
            ExitCode::FAILURE
        }
    }
}

/// 시나리오의 코스 이름(`training`, `calibration`, `map:<저장소 루트 기준 파일>`)으로 코스를 만든다.
fn build_course(name: &str) -> Result<CourseDef, String> {
    match name.trim().strip_prefix("map:") {
        Some(path) => map::load_map_course(Path::new(path.trim())),
        None => CourseId::parse(name)
            .map(CourseId::build)
            .ok_or_else(|| format!("unknown course: {name}")),
    }
}

/// 명령을 주지 않았을 때 출력하는 사용법.
const USAGE: &str = "usage: sim-tools --fetch-map <south,west,north,east> [--offline]
       sim-tools --audit-korea-data <folder> --pbf <pbf> --bbox <south,west,north,east>
       sim-tools --fetch-korea-pbf [--out <folder>] [--keep-generations <count>]
       sim-tools --extract-pbf <pbf> --bbox <south,west,north,east> [--margin <m>]
       sim-tools --audit-extract <generation folder> --pbf <pbf>
       sim-tools --compare-overpass <overpass graph> --extract <folder> --pbf <pbf> [--pick-points <lat,lon;...>]
       sim-tools --build-korea-data <pbf> [--out <folder>] [--clip <south,west,north,east>]
       sim-tools --korea-region <lat,lon>
       sim-tools --osm-anchors <lat,lon[;lat,lon...]> [--radius <m>]
       sim-tools --validate-map <course toml>
       sim-tools --check-result <scenario result json>
       sim-tools --measure-grade <route toml>... [--cache <elevation cache>] [--csv-dir <folder>]
       sim-tools --sample-grade <list> --out <folder> [--cache <elevation cache>] [--regions <folder>] [--csv-dir <folder>]";

/// 저장 경로들의 주행 경사를 방식별로 측정해 표로 출력한다. 고도 타일은 캐시만 쓰고 네트워크로 받지 않는다.
/// `--csv-dir`를 주면 경로마다 표본별 값을 `<경로 이름>.grade.csv`로 쓴다.
fn measure_grade_command(args: &[String]) -> ExitCode {
    let mut routes = Vec::new();
    let mut cache = PathBuf::from(sim_core::world::elevation_tiles::CACHE_DIR);
    let mut csv_dir = None;
    let mut rest = args.iter();
    while let Some(argument) = rest.next() {
        match argument.as_str() {
            "--measure-grade" => {}
            "--cache" => cache = rest.next().map(PathBuf::from).unwrap_or(cache),
            "--csv-dir" => csv_dir = rest.next().map(PathBuf::from),
            other => routes.push(PathBuf::from(other)),
        }
    }
    if routes.is_empty() {
        eprintln!("--measure-grade needs at least one route toml");
        return ExitCode::FAILURE;
    }
    let mut failed = false;
    for route in &routes {
        println!("== {}", route.display());
        failed |= !measure_and_print(route, &cache, csv_dir.as_deref());
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// 경로 하나를 캐시 고도로 측정해 방식별 표·진단·판정을 출력하고, `csv_dir`가 있으면 표본별 CSV를 쓴다. 성공하면 `true`.
fn measure_and_print(route: &Path, cache: &Path, csv_dir: Option<&Path>) -> bool {
    use sim_core::world::grade_profile::{
        self, BOUNDARY_ZONE_M, CSV_HEADER, GRADE_LIMIT, MAX_HEIGHT_CHANGE_M, SPREAD_SUSPECT_M,
    };
    let percent = |g: f32| format!("{:.1}%", g * 100.0);
    let share = |v: Option<f32>| v.map_or("-".to_owned(), |v| format!("{:.0}%", v * 100.0));
    let mut ok = true;
    {
        let report = match grade_profile::measure_route_file(route, cache, |name| {
            Err(format!("{name}: elevation tile is not cached (offline)"))
        }) {
            Ok(report) => report,
            Err(error) => {
                println!("   측정 실패: {error}");
                return false;
            }
        };
        println!(
            "   길이 {:.0} m, 폭 {:.1} m, 중심선 높이 {:.1}~{:.1} m",
            report.length_m, report.width_m, report.height_range_m.0, report.height_range_m.1
        );
        println!(
            "   {:<24} {:>8} {:>9} {:>8} {:>10} {:>9} {:>9} {:>9}",
            "방식",
            "최대",
            "위치(m)",
            "상위1%",
            format!(">{}", percent(GRADE_LIMIT)),
            "평균",
            "시작Δ(m)",
            "끝Δ(m)"
        );
        for v in &report.variants {
            println!(
                "   {:<24} {:>8} {:>9.0} {:>8} {:>10} {:>9} {:>9.2} {:>9.2}",
                v.name,
                percent(v.max_abs),
                v.max_at_s_m,
                percent(v.p99_abs),
                format!("{:.1}%", v.over_limit_ratio * 100.0),
                percent(v.mean_grade),
                v.start_shift_m,
                v.end_shift_m
            );
        }
        let d = &report.diagnostics;
        println!(
            "   칸 경계 ±{BOUNDARY_ZONE_M:.0} m: 경로의 {:.0}%, 현재 방식 상한 초과 중 {}; 경계 통과 {}회, 경계 앞뒤 경사 변화 최대 {} 평균 {}",
            d.boundary_share * 100.0,
            share(d.boundary_share_of_over),
            d.boundary_crossings,
            percent(d.boundary_jump_max),
            percent(d.boundary_jump_mean)
        );
        println!(
            "   도로 폭 방향 높이 차: 중앙값 {:.2} m, 상위1% {:.2} m, 최대 {:.2} m; 현재 방식 상한 초과 중 {SPREAD_SUSPECT_M:.0} m 이상 {}",
            d.spread_p50_m,
            d.spread_p99_m,
            d.spread_max_m,
            share(d.spread_suspect_share_of_over)
        );
        for f in &report.feasibility {
            let need = f
                .min_change_m
                .map_or("불가능(평균 경사 초과)".to_owned(), |m| {
                    format!("{m:.2} m")
                });
            let witness = f.witness.map_or("구성 불가".to_owned(), |(grade, change)| {
                format!(
                    "구성 프로파일 최대 경사 {} 최대 변경 {change:.2} m",
                    percent(grade)
                )
            });
            println!(
                "   판정[{}]: 평균 {}, 끝점 고정+상한 {} 최소 변경 {need}, 한도 {MAX_HEIGHT_CHANGE_M:.0} m → {} ({witness})",
                f.base,
                percent(f.mean_grade),
                percent(GRADE_LIMIT),
                if f.within_limit {
                    "생성 가능"
                } else {
                    "경고·거부"
                }
            );
        }
        if let Some(dir) = csv_dir {
            let name = route
                .file_stem()
                .map_or("route".into(), |s| s.to_string_lossy());
            let path = dir.join(format!("{name}.grade.csv"));
            let mut text = format!("{CSV_HEADER}\n");
            for row in &report.rows {
                let cells: Vec<String> = row.iter().map(|v| format!("{v:.4}")).collect();
                text.push_str(&cells.join(","));
                text.push('\n');
            }
            if let Err(error) =
                std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&path, text))
            {
                println!("   CSV 쓰기 실패 {}: {error}", path.display());
                ok = false;
            }
        }
    }
    ok
}

/// 표본 목록(`이름|위도,경도|방위각(도)|거리(m)` 한 줄씩, `#`은 주석)으로 경로를 만들어 저장하고 측정한다.
/// 중심 좌표에 가장 가까운 허용 도로 노드를 출발, 방위각·거리만큼 떨어진 목표에 가장 가까운 허용 도로 노드를
/// 도착으로 고른다(지역 보정은 적용하지 않음). 경로에 필요한 고도 타일은 `--cache`로 받아 둔다(네트워크).
fn sample_grade_command(args: &[String]) -> ExitCode {
    use sim_core::picker::region::{load_model, route_bbox};
    use sim_core::world::korea_data::{KOREA_DATA_DIR, KoreaData};
    use sim_core::world::route_evaluation::RouteDriveEvaluator;
    use sim_core::world::route_plan::{ROAD_GRAPH_CONFIG_PATH, searchable_with_access};
    let value = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .map(PathBuf::from)
    };
    let (Some(list), Some(out)) = (value("--sample-grade"), value("--out")) else {
        eprintln!("--sample-grade needs <list file> --out <folder>");
        return ExitCode::FAILURE;
    };
    let cache = value("--cache")
        .unwrap_or_else(|| PathBuf::from(sim_core::world::elevation_tiles::CACHE_DIR));
    let regions = value("--regions").unwrap_or_else(|| out.join("regions"));
    let csv_dir = value("--csv-dir");
    let text = match std::fs::read_to_string(&list) {
        Ok(text) => text,
        Err(error) => {
            eprintln!("{}: {error}", list.display());
            return ExitCode::FAILURE;
        }
    };
    let korea = match KoreaData::open(Path::new(KOREA_DATA_DIR)) {
        Ok(korea) => korea,
        Err(error) => {
            eprintln!("{KOREA_DATA_DIR}: {error}");
            return ExitCode::FAILURE;
        }
    };
    let mut failed = false;
    for line in text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let fields: Vec<&str> = line.split('|').map(str::trim).collect();
        let parsed = match fields.as_slice() {
            [name, point, bearing, distance] => parse_points(point)
                .ok()
                .and_then(|p| p.first().copied())
                .zip(
                    bearing
                        .parse::<f64>()
                        .ok()
                        .zip(distance.parse::<f64>().ok()),
                )
                .map(|(p, (b, d))| (*name, p, b, d)),
            _ => None,
        };
        let Some((name, start, bearing, distance)) = parsed else {
            println!("== {line}\n   목록 형식 오류(이름|위도,경도|방위각|거리)");
            failed = true;
            continue;
        };
        let (b, lat_m) = (bearing.to_radians(), 111_320.0);
        let target = [
            start[0] + distance * b.cos() / lat_m,
            start[1] + distance * b.sin() / (lat_m * start[0].to_radians().cos()),
        ];
        let route = out.join(format!("{name}.toml"));
        println!(
            "== {name} ({:.5},{:.5} → 방위 {bearing:.0}° {distance:.0} m)",
            start[0], start[1]
        );
        let planned = route_bbox(&[start], target)
            .and_then(|bbox| korea.region_snapshot_local_route(&bbox, &regions))
            .and_then(|(path, _)| load_model(&path, Path::new(ROAD_GRAPH_CONFIG_PATH)))
            .and_then(|(mut model, _)| {
                let allowed: std::collections::BTreeSet<&str> = model
                    .config
                    .allowed_highways
                    .iter()
                    .map(String::as_str)
                    .collect();
                // 목표에 가까운 도로 구간 가운데 점(교차로 노드가 아님)을 서로 다른 way에서 `count`개 고른다.
                let nearest = |goal: [f64; 2], count: usize| {
                    let distance = |p: [f64; 2]| {
                        ((p[0] - goal[0]) * lat_m).powi(2)
                            + ((p[1] - goal[1]) * lat_m * goal[0].to_radians().cos()).powi(2)
                    };
                    let mut best: Vec<(f64, [f64; 2])> = model
                        .ways
                        .iter()
                        .filter(|way| {
                            searchable_with_access(
                                way,
                                &allowed,
                                model.config.nav_rules,
                                model.config.include_restricted,
                            )
                        })
                        .filter_map(|way| {
                            way.nodes
                                .windows(2)
                                .map(|pair| {
                                    let (a, b) = (pair[0].pos, pair[1].pos);
                                    [(a.lat + b.lat) / 2.0, (a.lon + b.lon) / 2.0]
                                })
                                .map(|p| (distance(p), p))
                                .min_by(|x, y| x.0.total_cmp(&y.0))
                        })
                        .collect();
                    best.sort_by(|x, y| x.0.total_cmp(&y.0));
                    best.into_iter()
                        .take(count)
                        .map(|(_, p)| p)
                        .collect::<Vec<_>>()
                };
                let (froms, tos) = (nearest(start, 4), nearest(target, 6));
                let mut last_error = "no searchable road in the region".to_owned();
                for &from in &froms {
                    for &to in &tos {
                        model.set_points(&[from, to]);
                        match &model.planned {
                            Some(Ok(_)) => {
                                return model.save_with_elevation(
                                    &out,
                                    &format!("{name}.toml"),
                                    true,
                                );
                            }
                            Some(Err(error)) => last_error = error.clone(),
                            None => {}
                        }
                    }
                }
                Err(format!(
                    "경로 계획 거부(후보 {}쌍 모두): {last_error}",
                    froms.len() * tos.len()
                ))
            });
        if let Err(error) = planned {
            println!("   경로 생성 실패: {error}");
            failed = true;
            continue;
        }
        let elevation = RouteDriveEvaluator::load_map_file(&route)
            .and_then(|evaluator| evaluator.route_elevation(&cache));
        match elevation {
            Ok(Some(_)) => failed |= !measure_and_print(&route, &cache, csv_dir.as_deref()),
            Ok(None) => println!("   측정 제외: 지상 경로가 아님(다리·터널·층 구간 포함)"),
            Err(error) => {
                println!("   고도 받기 실패: {error}");
                failed = true;
            }
        }
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// `--osm-anchors` 기본 조사 반경(m). 보정 접속점 허용 오차 상한(20 m)보다 넓게 본다.
const DEFAULT_ANCHOR_RADIUS_M: f64 = 30.0;

/// `--korea-region` 명령: 전국 자료에서 가운데 1.5 km 지역을 꺼내 도로·장소 수와 걸린 시간을 출력한다(확인용, 파일을 쓰지 않음).
fn korea_region_command(center: &str) -> ExitCode {
    let result = parse_points(center).and_then(|points| {
        let [[lat, lon]] = points[..] else {
            return Err("give one <lat,lon>".to_owned());
        };
        let started = std::time::Instant::now();
        let data = korea_data::KoreaData::open(std::path::Path::new(korea_data::KOREA_DATA_DIR))?;
        let opened = started.elapsed().as_secs_f64();
        let region = data.region(&sim_core::picker::region::bbox_around(lat, lon)?)?;
        Ok((opened, started.elapsed().as_secs_f64() - opened, region))
    });
    match result {
        Ok((opened, read, region)) => {
            println!(
                "ways {} / places {} / snapshot {:.1} KiB",
                region.ways,
                region.places.len(),
                region.snapshot.len() as f64 / 1024.0
            );
            println!("time open: {opened:.3} s, region: {read:.3} s");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("korea region failed: {error}");
            ExitCode::FAILURE
        }
    }
}

/// `--osm-anchors` 명령: 확인 좌표들의 가운데 1.5 km 지역을 전국 자료에서 꺼내, 좌표마다 반경 안 도로의
/// 접속 후보(way·node ID, 인접 노드 쌍, 거리, 묶음 번호)를 출력한다. 보정 조사표 2절을 채우는 데 쓴다.
fn osm_anchors_command(points_text: &str, radius: Option<&String>) -> ExitCode {
    match probe_anchors(points_text, radius) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("osm anchors failed: {error}");
            ExitCode::FAILURE
        }
    }
}

/// `--osm-anchors`의 본체: 인자를 읽고 지역 자료를 꺼내 조사한 뒤 출력한다.
fn probe_anchors(points_text: &str, radius: Option<&String>) -> Result<(), String> {
    let radius_m = match radius {
        Some(text) => text
            .parse::<f64>()
            .map_err(|_| format!("--radius must be a number of metres, got `{text}`"))?,
        None => DEFAULT_ANCHOR_RADIUS_M,
    };
    let points: Vec<LatLon> = parse_points(points_text)?
        .into_iter()
        .map(|[lat, lon]| LatLon { lat, lon })
        .collect();
    let count = points.len() as f64;
    let center = LatLon {
        lat: points.iter().map(|p| p.lat).sum::<f64>() / count,
        lon: points.iter().map(|p| p.lon).sum::<f64>() / count,
    };
    let bbox = sim_core::picker::region::bbox_around(center.lat, center.lon)?;
    if let Some(outside) = points.iter().find(|p| {
        !(bbox.south..=bbox.north).contains(&p.lat) || !(bbox.west..=bbox.east).contains(&p.lon)
    }) {
        return Err(format!(
            "point {},{} is outside the 1.5 km region around the points' centre; probe it separately",
            outside.lat, outside.lon
        ));
    }
    let data = korea_data::KoreaData::open(std::path::Path::new(korea_data::KOREA_DATA_DIR))?;
    let ways = osm_graph::parse_graph_full(&data.region(&bbox)?.snapshot)?.ways;
    let allowed_owned = allowed_highways();
    let allowed = allowed_owned.iter().map(String::as_str).collect();
    let report = anchor_probe::probe(&ways, &allowed, &points, radius_m)?;
    print_anchor_report(&data.manifest, &bbox, radius_m, &report);
    Ok(())
}

/// 접속 후보 조사 결과를 기준 자료 판본과 함께 출력한다.
fn print_anchor_report(
    manifest: &korea_data::Manifest,
    bbox: &Bbox,
    radius_m: f64,
    report: &anchor_probe::ProbeReport,
) {
    let source = &manifest.source;
    println!(
        "base OSM: {} (sha256 {})",
        source.pbf_file_name, source.pbf_sha256
    );
    match source.replication_timestamp {
        Some(seconds) => println!("data time: {} UTC ({seconds})", utc_date_time(seconds)),
        None => println!("data time: not recorded"),
    }
    println!("roads pack sha256: {}", manifest.roads.sha256);
    println!(
        "region: {:.6},{:.6},{:.6},{:.6} / radius {radius_m} m",
        bbox.south, bbox.west, bbox.north, bbox.east
    );
    println!("groups: allowed roads joined by shared OSM node IDs inside this region only");
    for (index, point) in report.points.iter().enumerate() {
        println!();
        println!(
            "point {}: {:.7},{:.7}",
            index + 1,
            point.point.lat,
            point.point.lon
        );
        if point.candidates.is_empty() {
            println!("  no road within {radius_m} m");
        }
        for c in &point.candidates {
            let group = match c.group {
                Some(group) => {
                    let size = report.groups[group - 1].ways;
                    format!("group {group} ({size} ways)")
                }
                None => "not routable".to_owned(),
            };
            println!(
                "  way {} highway={} oneway={} name={} {:.1} m, {group}",
                c.way_id,
                c.highway.as_deref().unwrap_or("-"),
                c.oneway.as_deref().unwrap_or("-"),
                c.name.as_deref().unwrap_or("-"),
                c.distance_m
            );
            println!(
                "    osm_way = {} / between_nodes = [{}, {}] (segment #{}, {:.2} along)",
                c.way_id, c.between_nodes[0], c.between_nodes[1], c.segment_index, c.fraction
            );
            let end = if c.nearest_node_degree == 1 {
                ", dead end"
            } else {
                ""
            };
            println!(
                "    osm_node = {} at {:.1} m (degree {}{end})",
                c.nearest_node, c.nearest_node_m, c.nearest_node_degree
            );
        }
    }
}

/// 유닉스 초를 `YYYY-MM-DD HH:MM:SS` UTC 문자열로 바꾼다(그레고리력 날짜 계산).
fn utc_date_time(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let rest = seconds.rem_euclid(86_400);
    // 1970-01-01 기준 일수를 연·월·일로 바꾼다(3월 시작 400년 주기 방식).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// `--build-korea-data` 명령: 전국 PBF로 전국 지도 자료를 만들고 개수·크기·단계별 시간·최대 메모리를 출력한다.
fn build_korea_data_command(pbf: &str, out: Option<&String>, clip: Option<&String>) -> ExitCode {
    let clip = match clip.map(|text| Bbox::parse(text)) {
        None => None,
        Some(Ok(bbox)) => Some(bbox),
        Some(Err(error)) => {
            eprintln!("invalid --clip: {error}");
            return ExitCode::FAILURE;
        }
    };
    let out = PathBuf::from(out.map_or(korea_data::KOREA_DATA_DIR, String::as_str));
    match korea_data::build_from_file(std::path::Path::new(pbf), &out, clip.as_ref()) {
        Ok(report) => {
            let manifest = &report.manifest;
            let counts = &manifest.counts;
            println!("korea data: {}", out.display());
            println!(
                "roads {} / restrictions {} / places {} (buildings {}) / skipped ways {}",
                counts.roads,
                counts.restrictions,
                counts.places,
                counts.buildings,
                counts.skipped_ways
            );
            for pack in [&manifest.roads, &manifest.places] {
                println!(
                    "{}: {:.1} MiB in {} tiles",
                    pack.file,
                    pack.bytes as f64 / 1_048_576.0,
                    pack.tiles
                );
            }
            for (step, seconds) in &report.timings {
                println!("time {step}: {seconds:.2} s");
            }
            match pbf_extract::peak_memory_bytes() {
                Some(bytes) => println!("peak working set: {:.1} MiB", bytes as f64 / 1_048_576.0),
                None => println!("peak working set: not measured on this OS"),
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("korea data build failed: {error}");
            ExitCode::FAILURE
        }
    }
}

/// `위도,경도;위도,경도;...` 형식의 점 목록을 읽는다.
pub fn parse_points(text: &str) -> Result<Vec<[f64; 2]>, String> {
    text.split(';')
        .filter(|part| !part.trim().is_empty())
        .map(|part| {
            let values: Vec<f64> = part
                .split(',')
                .map(|value| value.trim().parse::<f64>())
                .collect::<Result<_, _>>()
                .map_err(|_| format!("`{part}` must be <lat>,<lon>"))?;
            match values[..] {
                [lat, lon] if lat.is_finite() && lon.is_finite() => Ok([lat, lon]),
                _ => Err(format!("`{part}` must be <lat>,<lon>")),
            }
        })
        .collect()
}

/// `--fetch-map` 명령: bbox 스냅샷을 백그라운드 작업으로 구해(받기 또는 캐시) 결과를 출력한다.
///
/// 성공하면 캐시 폴더와 기록을 표준 출력에, 실패하면 이유를 표준 오류에 쓰고 오류 종료 코드를 돌려준다.
fn fetch_map_command(bbox_text: &str, offline: bool) -> ExitCode {
    let result = Bbox::parse(bbox_text).and_then(|bbox| {
        let policy = if offline {
            FetchPolicy::CacheOnly
        } else {
            FetchPolicy::Refresh
        };
        FetchJob::start(
            PathBuf::from(map_fetch::CACHE_DIR),
            bbox,
            policy,
            FetchSettings::default(),
        )?
        .wait()
    });
    match result {
        Ok(obtained) => {
            if let Some(warning) = &obtained.warning {
                eprintln!("warning: {warning}");
            }
            let meta = &obtained.cached.meta;
            println!(
                "{} map snapshot: {}",
                if obtained.downloaded {
                    "downloaded"
                } else {
                    "cached"
                },
                obtained.cached.dir.display()
            );
            println!(
                "fetched_at {} / timestamp_osm_base {} / {} bytes",
                meta.fetched_at, meta.timestamp_osm_base, meta.bytes
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("map fetch failed: {error}");
            ExitCode::FAILURE
        }
    }
}

/// 도로 그래프 설정의 허용 도로 목록을 읽는다. 설정을 읽지 못하면 기본값을 쓰고 알린다.
fn allowed_highways() -> Vec<String> {
    std::fs::read_to_string(route_plan::ROAD_GRAPH_CONFIG_PATH)
        .map_err(|error| error.to_string())
        .and_then(|text| route_plan::parse_road_graph_config(&text))
        .map(|config| config.allowed_highways)
        .unwrap_or_else(|error| {
            eprintln!("warning: road graph config unavailable ({error}); using defaults");
            route_plan::RoadGraphConfig::default().allowed_highways
        })
}

/// `--extract-pbf` 명령: 로컬 PBF에서 지역을 추출해 세대 폴더와 측정값을 출력한다.
fn extract_pbf_command(pbf: &str, bbox_text: &str, margin: Option<&String>) -> ExitCode {
    let margin = match margin.map(|text| text.parse::<f64>()) {
        None => pbf_extract::DEFAULT_MARGIN_M,
        Some(Ok(value)) => value,
        Some(Err(_)) => {
            eprintln!("--margin must be a number of metres");
            return ExitCode::FAILURE;
        }
    };
    let result = Bbox::parse(bbox_text).and_then(|bbox| {
        pbf_extract::extract_pbf_file(
            std::path::Path::new(pbf),
            &bbox,
            margin,
            &allowed_highways(),
            std::path::Path::new(pbf_extract::EXTRACT_DIR),
        )
    });
    match result {
        Ok(report) => {
            println!("extract generation: {}", report.dir.display());
            println!(
                "national allowed roads: {} ways, {} nodes ({} without coordinates)",
                report.national_ways, report.national_nodes, report.missing_coords
            );
            println!(
                "region: {} ways, {} nodes checked, {} incomplete boundary node(s), margin {margin} m",
                report.ways, report.checked_nodes, report.incomplete_nodes
            );
            for (step, seconds) in &report.timings {
                println!("time {step}: {seconds:.2} s");
            }
            match report.peak_memory_bytes {
                Some(bytes) => println!("peak working set: {:.1} MiB", bytes as f64 / 1_048_576.0),
                None => println!("peak working set: not measured on this OS"),
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("PBF extract failed: {error}");
            ExitCode::FAILURE
        }
    }
}

/// `--audit-extract` 명령: 세대 폴더를 원본 PBF와 대조하고 문제를 출력한다. 문제가 있으면 오류 종료한다.
fn audit_extract_command(dir: &str, pbf: &str) -> ExitCode {
    let path = std::path::PathBuf::from(pbf);
    let open = || {
        std::fs::File::open(&path)
            .map(std::io::BufReader::new)
            .map_err(|error| format!("cannot open {}: {error}", path.display()))
    };
    let checked = pbf_extract::hash_file(&path).and_then(|source| {
        let (meta, _) =
            sim_core::world::road_snapshot::load_extract_generation(std::path::Path::new(dir))?;
        if meta.geofabrik.pbf_sha256 != source.sha256 {
            return Err(
                "the PBF is not the file this generation was extracted from (SHA-256 differs)"
                    .to_owned(),
            );
        }
        pbf_audit::audit_generation(open, std::path::Path::new(dir))
    });
    match checked {
        Ok(report) => {
            println!(
                "expected ways {}, snapshot ways {}, checked nodes {}",
                report.expected_ways, report.snapshot_ways, report.checked_nodes
            );
            for problem in &report.problems {
                println!("problem: {problem}");
            }
            println!("problems: {}", report.problem_count);
            if report.problem_count == 0 {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(error) => {
            eprintln!("audit failed: {error}");
            ExitCode::FAILURE
        }
    }
}

/// `--compare-overpass` 명령: 기존 Overpass 자료와 추출 세대의 차이를 분류해 출력한다.
fn compare_overpass_command(old: &str, dir: &str, pbf: &str, points: Option<&String>) -> ExitCode {
    let points = match points.map(|text| parse_points(text)) {
        None => Vec::new(),
        Some(Ok(points)) => points,
        Some(Err(error)) => {
            eprintln!("invalid --pick-points: {error}");
            return ExitCode::FAILURE;
        }
    };
    let path = std::path::PathBuf::from(pbf);
    let open = || {
        std::fs::File::open(&path)
            .map(std::io::BufReader::new)
            .map_err(|error| format!("cannot open {}: {error}", path.display()))
    };
    match pbf_compare::compare_with_overpass(
        std::path::Path::new(old),
        std::path::Path::new(dir),
        open,
        &points,
    ) {
        Ok(report) => {
            println!(
                "overpass base time: {}",
                report.base_time.as_deref().unwrap_or("unknown")
            );
            println!(
                "allowed-road ways: overpass {}, extract {}",
                report.ways.0, report.ways.1
            );
            for (label, count) in report.counts() {
                println!("{label}: {count}");
            }
            if let Some((overpass, extracted)) = report.route_success {
                println!(
                    "route plans succeeded: overpass={overpass}, extract={extracted}; route summaries equal={}",
                    report.route_summaries_equal.unwrap_or(false)
                );
            }
            for difference in &report.differences {
                println!(
                    "- [{}] {} {} {}",
                    difference.class.label(),
                    difference.kind,
                    difference.id,
                    difference.note
                );
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("compare failed: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 잘못된 받기 옵션은 다운로드 전에 거부하고 기본값·보관 개수를 읽는다.
    #[test]
    fn pbf_fetch_options_are_checked_before_network() {
        let parse = |words: &[&str]| {
            pbf_fetch_settings(
                &words
                    .iter()
                    .map(|word| (*word).to_owned())
                    .collect::<Vec<_>>(),
            )
        };
        let default = parse(&["--fetch-korea-pbf"]).unwrap();
        assert_eq!(default.out, PathBuf::from("cache/pbf"));
        assert_eq!(default.keep_generations, 2);
        let custom = parse(&[
            "--fetch-korea-pbf",
            "--out",
            "cache/custom",
            "--keep-generations",
            "3",
        ])
        .unwrap();
        assert_eq!(custom.out, PathBuf::from("cache/custom"));
        assert_eq!(custom.keep_generations, 3);
        for words in [
            vec!["--fetch-korea-pbf", "--out"],
            vec!["--fetch-korea-pbf", "--out", "--keep-generations", "2"],
            vec!["--fetch-korea-pbf", "--keep-generations", "0"],
            vec!["--fetch-korea-pbf", "--keep-generations", "-1"],
            vec!["--fetch-korea-pbf", "--fetch-map", "1,2,3,4"],
            vec!["--fetch-korea-pbf", "--out", "one", "--out", "two"],
            vec!["--fetch-korea-pbf", "--fetch-korea-pbf"],
        ] {
            assert!(parse(&words).is_err(), "{words:?}");
        }
    }

    /// 점 목록 인자: 세미콜론으로 나눈 위도·경도 쌍, 잘못된 값은 오류.
    #[test]
    fn points_are_parsed() {
        assert_eq!(
            parse_points("34.75,127.74; 34.74,127.75;").unwrap(),
            vec![[34.75, 127.74], [34.74, 127.75]]
        );
        assert!(parse_points("34.75").is_err());
        assert!(parse_points("a,b").is_err());
        assert!(parse_points("NaN,1").is_err());
    }

    /// 유닉스 초 → UTC 날짜·시각: 기준일, 윤년 2월 29일, 연말.
    #[test]
    fn utc_dates_are_formatted() {
        assert_eq!(utc_date_time(0), "1970-01-01 00:00:00");
        assert_eq!(utc_date_time(951_782_400), "2000-02-29 00:00:00");
        assert_eq!(utc_date_time(1_798_761_599), "2026-12-31 23:59:59");
    }

    /// 지도 코스 오프라인 검증 CLI 명령의 정상 동작 및 오류 반환을 검증한다.
    #[test]
    fn validate_map_command_checks_course() {
        let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        let valid_course = root.join("testdata/yeosu-expo/route-junctions.toml");
        assert_eq!(
            validate_map_command(valid_course.to_str().unwrap()),
            ExitCode::SUCCESS
        );

        let invalid_course = root.join("assets/maps/non-existent.toml");
        assert_eq!(
            validate_map_command(invalid_course.to_str().unwrap()),
            ExitCode::FAILURE
        );
    }
}
