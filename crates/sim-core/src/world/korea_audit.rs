//! 전국 팩의 표본 지역을 원본 PBF와 독립적으로 대조한다.
//! 변환기의 선택·인코딩 함수를 정답 생성에 쓰지 않는다. 단순 건물 way만 감사하며,
//! 현재 자료 형식이 지원하지 않는 건물 관계는 전국 개수를 별도로 보고한다.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

use osmpbf::{Element, ElementReader};
use serde::Serialize;

use super::korea_data::{KoreaData, PLACE_KEYS, ROAD_KEYS, ROAD_KINDS};
use super::map_fetch::Bbox;
use super::{osm_graph, pbf_extract};

type Point = [i32; 2];
type Tags = BTreeMap<String, String>;

/// 표본 지역 감사 결과. 문제 목록은 최대 50건이고 전체 수는 따로 센다.
#[derive(Debug, Default, Serialize)]
pub struct AuditReport {
    pub mapped_tree_nodes: usize,
    pub footway_ways: usize,
    pub road_surfaces: BTreeMap<String, usize>,
    pub expected_roads: usize,
    pub expected_buildings: usize,
    pub bridge_ways: usize,
    pub tunnel_ways: usize,
    pub layer_ways: usize,
    /// 표본과 무관한 전국 집계이며 현재 형식의 미지원 범위를 숨기지 않는다.
    pub unsupported_building_relations_nationwide: usize,
    pub tagged_roads: Vec<TaggedRoad>,
    pub problem_count: usize,
    pub problems: Vec<String>,
}

/// 다리·터널·층 표본의 원본 ID·태그·첫 좌표.
#[derive(Debug, Serialize)]
pub struct TaggedRoad {
    pub id: u64,
    pub tags: Tags,
    pub first_e7: Point,
}

impl AuditReport {
    /// 전체 문제 수를 세되 터미널·보고서 크기를 제한한다.
    fn problem(&mut self, message: String) {
        self.problem_count += 1;
        if self.problems.len() < 50 {
            self.problems.push(message);
        }
    }
}

/// 원본 해시와 팩 해시를 먼저 대조한 뒤 지정 지역의 도로·건물 보존을 감사한다.
pub fn audit_file(pbf: &Path, directory: &Path, bbox: &Bbox) -> Result<AuditReport, String> {
    let source = pbf_extract::hash_file(pbf)?;
    let data = KoreaData::open(directory)?;
    if data.manifest.source.pbf_sha256 != source.sha256
        || data.manifest.source.pbf_bytes != source.bytes
    {
        return Err("audit PBF differs from the dataset source".into());
    }
    if data.manifest.source.clip.is_some() {
        return Err("regional audit requires a complete nationwide dataset".into());
    }
    data.verify()?;
    audit(
        || {
            std::fs::File::open(pbf)
                .map(std::io::BufReader::new)
                .map_err(|e| e.to_string())
        },
        &data,
        bbox,
    )
}

/// 원본 노드 좌표를 한 번 모으고 way를 읽어 기대값을 정한다. 메모리·시간 측정은 변환과 별도다.
fn audit<R: Read + Send>(
    open: impl Fn() -> Result<R, String>,
    data: &KoreaData,
    bbox: &Bbox,
) -> Result<AuditReport, String> {
    bbox.validate()?;
    let region = data.region(bbox)?;
    let roads: BTreeMap<_, _> = osm_graph::parse_overpass_graph(&region.snapshot)?
        .into_iter()
        .map(|road| (road.id, road))
        .collect();
    let buildings: BTreeMap<_, _> = region
        .places
        .iter()
        .filter(|place| place.id.starts_with("way/") && place.tags.contains_key("building"))
        .map(|place| (place.id.clone(), place))
        .collect();
    let mut nodes: Vec<(i64, Point)> = Vec::new();
    let mut report = AuditReport::default();
    ElementReader::new(open()?)
        .for_each(|element| match element {
            Element::Node(node) => {
                if touches(bbox, &[[node.decimicro_lat(), node.decimicro_lon()]])
                    && node.tags().any(|(k, v)| k == "natural" && v == "tree")
                {
                    report.mapped_tree_nodes += 1;
                }
                nodes.push((node.id(), [node.decimicro_lat(), node.decimicro_lon()]))
            }
            Element::DenseNode(node) => {
                if touches(bbox, &[[node.decimicro_lat(), node.decimicro_lon()]])
                    && node.tags().any(|(k, v)| k == "natural" && v == "tree")
                {
                    report.mapped_tree_nodes += 1;
                }
                nodes.push((node.id(), [node.decimicro_lat(), node.decimicro_lon()]))
            }
            _ => {}
        })
        .map_err(|e| format!("audit PBF nodes: {e}"))?;
    nodes.sort_unstable_by_key(|node| node.0);
    let mut expected_road_ids = std::collections::BTreeSet::new();
    let mut expected_building_ids = std::collections::BTreeSet::new();
    ElementReader::new(open()?)
        .for_each(|element| {
            if let Element::Relation(relation) = element {
                if relation.tags().any(|(key, _)| key == "building") {
                    report.unsupported_building_relations_nationwide += 1;
                }
                return;
            }
            let Element::Way(way) = element else {
                return;
            };
            let tags: Tags = way
                .tags()
                .map(|(key, value)| (key.to_owned(), value.to_owned()))
                .collect();
            let road = tags
                .get("highway")
                .is_some_and(|kind| ROAD_KINDS.contains(&kind.as_str()));
            let refs: Vec<_> = way.refs().collect();
            let building = tags.contains_key("building")
                && !tags.contains_key("highway")
                && refs.len() >= 4
                && refs.first() == refs.last();
            let footway = tags.get("highway").is_some_and(|v| v == "footway");
            if !road && !building && !footway {
                return;
            }
            let points: Vec<_> = refs
                .iter()
                .map(|id| {
                    nodes
                        .binary_search_by_key(id, |node| node.0)
                        .ok()
                        .map(|index| nodes[index].1)
                })
                .collect();
            // 불완전 윤곽도 알려진 점이 표본 안이면 오류로 남긴다.
            let known: Vec<_> = points.iter().flatten().copied().collect();
            if !touches(bbox, &known) {
                return;
            }
            if footway {
                report.footway_ways += 1;
                return;
            }
            if road {
                *report
                    .road_surfaces
                    .entry(
                        tags.get("surface")
                            .cloned()
                            .unwrap_or_else(|| "(unknown)".into()),
                    )
                    .or_default() += 1;
            }
            let Some(mut points) = points.into_iter().collect::<Option<Vec<_>>>() else {
                report.problem(format!("source way {} has missing nodes", way.id()));
                return;
            };
            let Ok(id) = u64::try_from(way.id()) else {
                return;
            };
            if road {
                expected_road_ids.insert(id);
                report.expected_roads += 1;
                report.bridge_ways += usize::from(tags.contains_key("bridge"));
                report.tunnel_ways += usize::from(tags.contains_key("tunnel"));
                report.layer_ways += usize::from(tags.contains_key("layer"));
                if ["bridge", "tunnel", "layer"]
                    .iter()
                    .any(|key| tags.contains_key(*key))
                {
                    report.tagged_roads.push(TaggedRoad {
                        id,
                        tags: tags.clone(),
                        first_e7: points[0],
                    });
                }
                match roads.get(&id) {
                    None => report.problem(format!("missing road way/{id}")),
                    Some(actual) => {
                        let actual_nodes: Vec<_> =
                            actual.nodes.iter().map(|node| node.id as i64).collect();
                        let actual_points: Vec<_> = actual
                            .nodes
                            .iter()
                            .map(|node| e7(node.pos.lat, node.pos.lon))
                            .collect();
                        if actual_nodes != refs
                            || actual_points != points
                            || actual.tags != kept(&tags, &ROAD_KEYS)
                        {
                            report.problem(format!(
                                "road way/{id} nodes, coordinates or tags differ"
                            ));
                        }
                    }
                }
            } else {
                let key = format!("way/{id}");
                expected_building_ids.insert(key.clone());
                report.expected_buildings += 1;
                points.pop();
                match buildings.get(&key) {
                    None => report.problem(format!("missing building {key}")),
                    Some(actual) => {
                        let actual_points: Vec<_> = actual
                            .outline
                            .iter()
                            .map(|point| e7(point.lat, point.lon))
                            .collect();
                        if actual_points != points || actual.tags != kept(&tags, &PLACE_KEYS) {
                            report.problem(format!("building {key} outline or tags differ"));
                        }
                    }
                }
            }
        })
        .map_err(|e| format!("audit PBF ways: {e}"))?;
    for id in roads.keys().filter(|id| !expected_road_ids.contains(id)) {
        report.problem(format!("unexpected road way/{id}"));
    }
    for id in buildings
        .keys()
        .filter(|id| !expected_building_ids.contains(*id))
    {
        report.problem(format!("unexpected building {id}"));
    }
    report.tagged_roads.sort_by_key(|road| road.id);
    Ok(report)
}

/// 형식 계약상 보존하는 태그만 원본에서 고른다. 실제 값은 원본과 그대로 대조한다.
fn kept(tags: &Tags, keys: &[&str]) -> Tags {
    tags.iter()
        .filter(|(key, _)| keys.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

/// 표시 좌표를 원본 정밀도인 1e-7도 정수로 돌린다.
fn e7(lat: f64, lon: f64) -> Point {
    [(lat * 1e7).round() as i32, (lon * 1e7).round() as i32]
}

/// 변환기의 Liang–Barsky 대신 사각형 변과 선분 방향 판정으로 교차를 검사한다.
fn touches(bbox: &Bbox, points: &[Point]) -> bool {
    let south_west = [bbox.south * 1e7, bbox.west * 1e7];
    let north_east = [bbox.north * 1e7, bbox.east * 1e7];
    let corners = [
        south_west,
        [south_west[0], north_east[1]],
        north_east,
        [north_east[0], south_west[1]],
        south_west,
    ];
    let points: Vec<_> = points
        .iter()
        .map(|p| [f64::from(p[0]), f64::from(p[1])])
        .collect();
    points
        .iter()
        .any(|point| (0..2).all(|i| point[i] >= south_west[i] && point[i] <= north_east[i]))
        || points.windows(2).any(|pair| {
            corners
                .windows(2)
                .any(|edge| intersects(pair[0], pair[1], edge[0], edge[1]))
        })
}

/// 두 선분의 양쪽 방향과 경계 범위를 대조해 교차·끝점 접촉·공선 겹침을 판정한다.
fn intersects(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let direction = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
        (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
    };
    (0..2).all(|i| a[i].min(b[i]) <= c[i].max(d[i]) && c[i].min(d[i]) <= a[i].max(b[i]))
        && direction(a, b, c) * direction(a, b, d) <= 0.0
        && direction(c, d, a) * direction(c, d, b) <= 0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::korea_data;
    use crate::world::osm_graph::fixtures;
    use crate::world::pbf_fixture::Fixture;
    use std::io::Cursor;
    use std::path::PathBuf;

    struct Dataset(PathBuf);

    impl Dataset {
        /// 시험마다 독립된 팩을 생성하고 원본 파일은 필요하지 않게 한다.
        fn build(fixture: &Fixture) -> Self {
            let root = std::env::temp_dir().join(format!(
                "sim-korea-audit-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let bytes = fixture.to_pbf();
            let source = pbf_extract::PbfSource {
                file_name: "fixture.pbf".into(),
                bytes: bytes.len() as u64,
                sha256: crate::world::road_snapshot::sha256_hex(&bytes),
            };
            korea_data::build(|| Ok(Cursor::new(bytes.clone())), &source, &root, None).unwrap();
            Self(std::fs::canonicalize(root).unwrap())
        }

        /// 기대 자료의 PBF를 다시 읽어 실제 팩과 비교한다.
        fn check(&self, source: &Fixture) -> AuditReport {
            let bytes = source.to_pbf();
            audit(
                || Ok(Cursor::new(bytes.clone())),
                &KoreaData::open(&self.0).unwrap(),
                &bbox(),
            )
            .unwrap()
        }
    }

    impl Drop for Dataset {
        /// 절대 경로가 임시 루트의 전용 직접 자식임을 확인한 뒤 시험 팩만 정리한다.
        fn drop(&mut self) {
            let path = std::fs::canonicalize(&self.0).unwrap();
            let temp = std::fs::canonicalize(std::env::temp_dir()).unwrap();
            assert_eq!(path.parent(), Some(temp.as_path()));
            assert!(
                path.file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .starts_with("sim-korea-audit-")
            );
            std::fs::remove_dir_all(path).unwrap();
        }
    }

    /// 양 끝이 밖인 도로가 가로지르는 100 m 표본 영역을 만든다.
    fn bbox() -> Bbox {
        let sw = fixtures::offset(-50.0, -50.0);
        let ne = fixtures::offset(50.0, 50.0);
        Bbox {
            south: sw.lat,
            west: sw.lon,
            north: ne.lat,
            east: ne.lon,
        }
    }

    /// 다리·터널·층과 건물 윤곽·높이 태그를 손으로 지정한 기준 PBF를 만든다.
    fn fixture(dense: bool) -> Fixture {
        Fixture {
            dense,
            node_tags: vec![(8, vec![("building", "yes"), ("name", "점 건물")])],
            nodes: vec![
                (1, -100.0, 0.0, None),
                (2, 100.0, 0.0, None),
                (3, -100.0, -20.0, None),
                (4, 100.0, -20.0, None),
                (5, 10.0, 10.0, None),
                (6, 20.0, 10.0, None),
                (7, 20.0, 20.0, None),
                (8, 10.0, 20.0, None),
            ],
            ways: vec![
                (
                    10,
                    vec![("highway", "service"), ("bridge", "yes"), ("layer", "1")],
                    vec![1, 2],
                    None,
                ),
                (
                    20,
                    vec![("highway", "service"), ("tunnel", "yes"), ("layer", "-1")],
                    vec![3, 4],
                    None,
                ),
                (
                    30,
                    vec![
                        ("building", "yes"),
                        ("height", "9"),
                        ("building:levels", "3"),
                    ],
                    vec![5, 6, 7, 8, 5],
                    None,
                ),
            ],
            relations: vec![(
                40,
                vec![("type", "multipolygon"), ("building", "yes")],
                vec![("way", 30, "outer")],
            )],
            ..Fixture::default()
        }
    }

    #[test]
    /// 기준 도로·건물을 빠짐없이 대조하고 미지원 건물 관계를 별도 집계한다.
    fn source_tags_nodes_and_building_outlines_match() {
        for dense in [false, true] {
            let source = fixture(dense);
            let data = Dataset::build(&source);
            let report = data.check(&source);
            assert_eq!(report.problem_count, 0, "{:?}", report.problems);
            assert_eq!((report.expected_roads, report.expected_buildings), (2, 1));
            assert_eq!(
                (report.bridge_ways, report.tunnel_ways, report.layer_ways),
                (1, 1, 2)
            );
            assert_eq!(
                report
                    .tagged_roads
                    .iter()
                    .map(|road| road.id)
                    .collect::<Vec<_>>(),
                vec![10, 20]
            );
            assert_eq!(report.unsupported_building_relations_nationwide, 1);
        }
    }

    #[test]
    /// 도로 태그 변경·노드 순서 변경과 건물 좌표·높이 변경을 각각 탐지한다.
    fn altered_records_are_detected() {
        let source = fixture(true);
        for case in ["tag", "nodes", "outline", "height", "missing"] {
            let mut altered = source.clone();
            match case {
                "tag" => altered.ways[0].1[1].1 = "no",
                "nodes" => altered.ways[0].2.reverse(),
                "outline" => altered.nodes[4].1 += 1.0,
                "height" => altered.ways[2].1[1].1 = "12",
                "missing" => {
                    altered.ways.remove(0);
                }
                _ => unreachable!(),
            }
            let data = Dataset::build(&altered);
            let report = data.check(&source);
            assert_eq!(report.problem_count, 1, "{case}: {:?}", report.problems);
        }
    }

    #[test]
    /// 원본과 판본이 다른 PBF를 감사하는 실수를 파일 해시 대조로 거부한다.
    fn wrong_source_file_is_refused() {
        let source = fixture(true);
        let data = Dataset::build(&source);
        let path = data.0.join("wrong.pbf");
        std::fs::write(&path, b"wrong source").unwrap();
        assert!(
            audit_file(&path, &data.0, &bbox())
                .unwrap_err()
                .contains("differs")
        );
    }
}
