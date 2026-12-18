//! 주행 코스 도메인 로직 중 엔진과 무관한 부분(개발 코스 정의, 교차로 면, 굽은 도로 형상,
//! 지도 코스·OSM 그래프·지역 받기·스냅샷·경로 계산, 건물·장소 고르기, Geofabrik PBF 추출·대조).
//!
//! 화면 메시 생성은 Godot 쪽(`sim-godot` 형상 사전 → GDScript)에서 이 데이터로 한다.

pub mod anchor_probe;
pub mod autopilot;
pub mod building;
pub mod course;
pub mod course_files;
pub mod elevation;
pub mod elevation_tiles;
pub mod grade_profile;
pub mod junction;
pub mod korea_audit;
pub mod korea_data;
pub mod map;
pub mod map_fetch;
pub mod map_patch;
pub mod map_patch_graph;
pub mod osm_graph;
pub mod pbf_audit;
pub mod pbf_compare;
pub mod pbf_extract;
#[cfg(test)]
pub(crate) mod pbf_fixture;
pub mod pbf_source;
pub mod pedestrians;
pub mod places;
pub mod road_blocks;
pub mod road_geom;
pub mod road_polygons;
pub mod road_snapshot;
pub mod road_surface;
pub mod route;
pub mod route_guidance;
pub mod route_plan;
pub mod scenery;
#[cfg(test)]
pub mod test_drive;

pub use course::{CourseDef, CourseId, ShapeError};

pub mod road_network;

pub mod block_route;

pub mod block_route_file;

pub mod road_area;
pub mod route_evaluation;
