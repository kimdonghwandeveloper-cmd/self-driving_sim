//! 지도 경로에서만 쓰는 왕복 보행자. 시나리오와 같은 차체 겹침 규칙으로 기록한다.
use std::path::Path;

use glam::Vec2;
use serde::Deserialize;

use super::course::{CourseDef, StripKind};
use super::road_polygons::{PolygonIndex, RoadLine};
use crate::scenario::{
    HazardDef,
    run::{HazardView, PedestrianReaction},
};
use crate::session::DT;
use crate::vehicle::{Motion, collision::VEHICLE_FOOTPRINT};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    enabled: bool,
}

/// 설정 파일이 없는 기존 설치에서는 보행자를 표시한다.
pub fn enabled(dir: &Path) -> Result<bool, String> {
    match std::fs::read_to_string(dir.join("pedestrians.toml")) {
        Ok(text) => toml::from_str::<Settings>(&text)
            .map(|s| s.enabled)
            .map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e.to_string()),
    }
}

#[derive(Default)]
pub struct Pedestrians {
    walkers: Vec<Walker>,
    pub collisions: usize,
}

struct Walker {
    def: HazardDef,
    length: f32,
    phase: f32,
    walk_tick: u64,
    reaction: PedestrianReaction,
}

impl Walker {
    /// 틱에서 직접 왕복 위치와 진행 방향을 구해 프레임 간 누적 오차를 피한다.
    fn pose(&self) -> (Vec2, f32, f32) {
        let walked = self.phase + self.walk_tick as f32 * DT * self.def.speed_mps;
        let cycle = walked % (2.0 * self.length);
        let returning = cycle >= self.length;
        let distance = if returning {
            2.0 * self.length - cycle
        } else {
            cycle
        };
        let (center, mut heading) = self.def.pose_at(distance).expect("왕복 경로의 끝점 유지");
        if returning {
            heading += std::f32::consts::PI;
        }
        (center, heading, walked)
    }
}

impl Pedestrians {
    /// 보행 중심선을 1 m 이하 간격으로 검사해 차량 노면을 만나면 끊고 가장 긴 구간에서 왕복한다.
    pub fn on_walkways(course: &CourseDef, lines: &[RoadLine]) -> Self {
        let polygons: Vec<_> = course.areas.iter().map(|a| a.boundary.clone()).collect();
        let road = PolygonIndex::new(&polygons);
        let mut result = Self::default();
        for line in lines {
            let mut path = Vec::new();
            let mut best = Vec::new();
            for pair in line.points.windows(2) {
                let steps = pair[0].distance(pair[1]).ceil() as usize;
                for i in 0..steps {
                    let p = pair[0].lerp(pair[1], i as f32 / steps as f32);
                    if [Vec2::ZERO, Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y]
                        .iter()
                        .any(|offset| road.contains(p + *offset))
                    {
                        if path.len() > best.len() {
                            best = std::mem::take(&mut path);
                        }
                        path.clear();
                    } else {
                        path.push(p);
                    }
                }
            }
            if path.len() > best.len() {
                best = path;
            }
            if best.len() >= 10 {
                let seed = best[0].x.to_bits().wrapping_mul(16777619) ^ best[0].y.to_bits();
                result.add("walk", best, seed);
            }
            if result.walkers.len() == 32 {
                break;
            }
        }
        result
    }

    /// 경로 거리별로 보행 구간을 나누고 교차로 진입 직전 횡단을 추가한다.
    pub fn new(course: &CourseDef) -> Self {
        let mut result = Self::default();
        let guide = &course.route_guidance;
        let Some(&length) = guide.distances_m.last() else {
            return result;
        };
        if length < 6.0 {
            return result;
        }
        let mut seed = 0x811c9dc5_u32;
        for p in &guide.points {
            for coord in p.to_array() {
                seed = (seed ^ coord.to_bits()).wrapping_mul(16777619);
            }
        }
        let count = ((length / 65.0).ceil() as usize).min(24);
        let spacing = length / count as f32;
        for i in 0..count {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let center = spacing * (i as f32 + 0.5);
            let radius = (spacing * 0.4).min(15.0);
            // 교차로를 따라 모서리를 가로지르지 않도록 한쪽에서만 왕복한다.
            let mut start = center - radius;
            let mut end = center + radius;
            for turn in &guide.turns {
                if turn.distance_m < center {
                    start = start.max(turn.distance_m + 6.0);
                } else {
                    end = end.min(turn.distance_m - 6.0);
                }
            }
            if end - start < 2.0 {
                continue;
            }
            let steps = ((end - start) / 2.0).ceil() as usize;
            let mut path = Vec::new();
            for j in 0..=steps {
                let d = start + (end - start) * j as f32 / steps as f32;
                let Some(edges) = road_edges(course, d) else {
                    break;
                };
                path.push(edges[(seed % 2) as usize]);
            }
            result.add("walk", path, seed);
        }
        let mut last = -100.0;
        let limit = ((length / 150.0).ceil() as usize).min(8);
        let mut crossings = 0;
        for turn in &guide.turns {
            if crossings == limit {
                break;
            }
            if turn.distance_m < 16.0 || turn.distance_m - last < 55.0 {
                continue;
            }
            if let Some(edges) = road_edges(course, turn.distance_m - 9.0) {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                result.add("cross", edges.to_vec(), seed);
                last = turn.distance_m;
                crossings += 1;
            }
        }
        result
    }

    /// 지나치게 짧은 경로를 거르고 코스 시드에서 속도와 시작 위상을 고른다.
    fn add(&mut self, kind: &str, path: Vec<Vec2>, seed: u32) {
        let length: f32 = path.windows(2).map(|pair| pair[0].distance(pair[1])).sum();
        if length < 1.0 {
            return;
        }
        self.walkers.push(Walker {
            def: HazardDef {
                id: format!("{kind}-{}", self.walkers.len()),
                path_m: path.iter().map(Vec2::to_array).collect(),
                speed_mps: 1.1 + (seed % 41) as f32 * 0.01,
                size_m: [0.6, 0.6],
                height_m: 1.7,
                remain_at_end: true,
            },
            length,
            phase: (seed >> 16) as f32 / 65536.0 * length * 2.0,
            walk_tick: 0,
            reaction: PedestrianReaction::default(),
        });
    }

    /// 물리 틱 끝에 보행자별 새 접촉만 센다. 복귀할 때는 시작 위상으로 돌아간다.
    pub fn advance(&mut self, motion: &Motion, reset: bool) {
        if reset {
            self.collisions = 0;
        }
        let body = VEHICLE_FOOTPRINT.rect_at(motion);
        for walker in &mut self.walkers {
            if reset {
                walker.walk_tick = 0;
                walker.reaction = PedestrianReaction::default();
                continue;
            }
            if !walker.reaction.hit() {
                walker.walk_tick += 1;
            }
            let (center, heading, _) = walker.pose();
            if walker
                .reaction
                .update(body, walker.def.rect_at(center, heading))
            {
                self.collisions += 1;
            }
        }
    }

    /// 현 틱에 차체와 겹친 보행자가 있는지 반환한다.
    pub fn touching(&self) -> bool {
        self.walkers.iter().any(|w| w.reaction.touching)
    }

    /// 충돌 검사와 같은 틱의 위치와 보폭을 시나리오 모델에 전달한다.
    pub fn views(&self) -> Vec<HazardView> {
        self.walkers
            .iter()
            .map(|walker| {
                let (center, heading_rad, stride_m) = walker.pose();
                HazardView {
                    id: walker.def.id.clone(),
                    reaction: walker.reaction.pose(),
                    center,
                    heading_rad,
                    stride_m,
                    size_m: walker.def.size_m,
                    height_m: walker.def.height_m,
                }
            })
            .collect()
    }
}

/// 안내선의 거리 표본과 가장 가까운 노면 단면을 찾아 양쪽 연석 바깥으로 1 m씩 확장한다.
fn road_edges(course: &CourseDef, distance: f32) -> Option<[Vec2; 2]> {
    let guide = &course.route_guidance;
    let i = guide
        .distances_m
        .partition_point(|&d| d < distance)
        .clamp(1, guide.points.len() - 1);
    let a = guide.points[i - 1];
    let b = guide.points[i];
    let point = a + (b - a).normalize_or_zero() * (distance - guide.distances_m[i - 1]);
    let mut nearest = None;
    let mut best = f32::INFINITY;
    for strip in course.strips.iter().filter(|s| s.kind == StripKind::Road) {
        for (l, r) in strip.left.windows(2).zip(strip.right.windows(2)) {
            let start = (l[0] + r[0]) * 0.5;
            let delta = (l[1] + r[1]) * 0.5 - start;
            let t = ((point - start).dot(delta) / delta.length_squared().max(1e-6)).clamp(0.0, 1.0);
            let offset = point.distance_squared(start + delta * t);
            if offset < best {
                let left = l[0].lerp(l[1], t);
                let right = r[0].lerp(r[1], t);
                let across = (right - left).normalize_or_zero();
                nearest = Some([left - across, right + across]);
                best = offset;
            }
        }
    }
    nearest
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 여수 안내선과 교차로에서 만든 배치·틱별 위치·리셋이 동일한지 검사한다.
    #[test]
    fn pedestrians_repeat_on_route_and_reset() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../testdata/yeosu-expo/route-junctions.toml");
        let course = crate::world::map::load_map_course(&path).unwrap();
        let mut first = Pedestrians::new(&course);
        let mut second = Pedestrians::new(&course);
        let initial = first.views();
        assert!(initial.len() <= 32);
        assert!(initial.iter().any(|v| v.id.starts_with("walk-")));
        assert!(initial.iter().any(|v| v.id.starts_with("cross-")));
        for _ in 0..256 {
            first.advance(&course.start, false);
            second.advance(&course.start, false);
            assert_eq!(first.views(), second.views());
        }
        assert_ne!(initial, first.views());
        first.advance(&course.start, true);
        assert_eq!(initial, first.views());
    }

    /// 횡단 보행자와 여러 틱 겹쳐도 한 번만 세고 재접촉을 별도로 센다.
    #[test]
    fn pedestrians_count_contact_edges() {
        let mut group = Pedestrians::default();
        group.add("cross", vec![-Vec2::X, Vec2::X], 0);
        let motion = Motion::default();
        for _ in 0..64 {
            group.advance(&motion, false);
        }
        assert_eq!(group.collisions, 1);
        let hit = group.views();
        assert_eq!(hit[0].reaction, ("hit", 1.0));
        group.advance(&motion, false);
        assert_eq!(hit, group.views());
        group.advance(
            &Motion {
                x_m: 20.0,
                ..motion
            },
            false,
        );
        group.advance(&motion, false);
        assert_eq!(group.collisions, 2);
        group.advance(&motion, true);
        assert_eq!(group.collisions, 0);
        assert_eq!(group.views()[0].reaction, ("", 0.0));
    }

    /// 정차·이탈은 근접 경보를 만들지 않고 접근 후 접촉하면 충돌 반응이 우선한다.
    #[test]
    fn pedestrian_warning_requires_approach_and_expires() {
        use crate::vehicle::GroundRect;
        let mut reaction = PedestrianReaction::default();
        let person = GroundRect::axis_aligned(Vec2::ZERO, Vec2::splat(0.6));
        let mut body = GroundRect::axis_aligned(Vec2::X * 1.8, Vec2::splat(2.0));
        for _ in 0..3 {
            assert!(!reaction.update(body, person));
            body.center.x += 0.05;
        }
        assert_eq!(reaction.pose(), ("", 0.0));
        body.center.x = 1.7;
        assert!(!reaction.update(body, person));
        assert_eq!(reaction.pose(), ("near", 1.0));
        body.center.x = 1.0;
        assert!(reaction.update(body, person));
        assert_eq!(reaction.pose(), ("hit", 1.0));
        body.center.x = 4.0;
        for _ in 0..128 {
            assert!(!reaction.update(body, person));
        }
        assert_eq!(reaction.pose(), ("", 0.0));
    }
}
