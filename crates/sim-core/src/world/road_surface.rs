//! OSM 도로 태그로 노면·연석을 정하고, 실제 노면 띠와 같은 영역에서만 구름 저항을 더한다.
use super::course::{ColliderKind, Strip, StripKind};
use super::map::RoadPiece;
use super::{building, road_geom};
use glam::Vec2;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Surface {
    #[default]
    Asphalt,
    Concrete,
    Dirt,
    Sand,
    Gravel,
    Pavers,
}

impl Surface {
    /// Godot 재질 표의 키를 반환한다.
    pub fn name(self) -> &'static str {
        match self {
            Self::Asphalt => "asphalt",
            Self::Concrete => "concrete",
            Self::Dirt => "dirt",
            Self::Sand => "sand",
            Self::Gravel => "gravel",
            Self::Pavers => "pavers",
        }
    }

    /// 비포장 연습용 추가 구름 저항 계수(실측값 아님).
    pub fn extra_resistance(self) -> f32 {
        match self {
            Self::Dirt => 0.025,
            Self::Sand => 0.055,
            _ => 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadStyle {
    pub surface: Surface,
    pub curb: bool,
}

impl RoadStyle {
    /// 별도 태그가 없는 접속면은 팔의 공통 재질을 따르고 혼합이면 기본 포장을 쓴다.
    /// 적어도 한 팔이 연석을 요청할 때만 교차로 모서리 연석을 유지한다.
    pub fn junction(styles: impl IntoIterator<Item = Self>) -> Self {
        let mut styles = styles.into_iter();
        let mut result = styles.next().expect("junction must have an incident road");
        for style in styles {
            if style.surface != result.surface {
                result.surface = Surface::Asphalt;
            }
            result.curb |= style.curb;
        }
        result
    }

    /// 명시된 연석 태그를 우선하고, 없으면 비포장·농로·골목에만 연석 없음을 추정한다.
    pub fn from_tags(highway: &str, tags: &BTreeMap<String, String>) -> Self {
        let tag = |key| tags.get(key).map(String::as_str);
        let surface = match tag("surface") {
            Some("sand") => Surface::Sand,
            Some("ground" | "dirt" | "earth" | "mud" | "unpaved") => Surface::Dirt,
            Some("gravel" | "fine_gravel" | "compacted" | "pebblestone") => Surface::Gravel,
            Some("paving_stones" | "sett" | "cobblestone") => Surface::Pavers,
            Some("concrete" | "concrete:plates" | "concrete:lanes") => Surface::Concrete,
            None if highway == "track" => Surface::Dirt,
            _ => Surface::Asphalt,
        };
        let curb = match tag("kerb") {
            Some("no" | "flush") => false,
            Some("yes" | "raised" | "lowered" | "rolled") => true,
            _ => {
                !matches!(surface, Surface::Dirt | Surface::Gravel | Surface::Sand)
                    && highway != "track"
                    && tag("service") != Some("alley")
            }
        };
        Self { surface, curb }
    }
}

/// 형상을 다시 필렛하지 않고 재질 경계에서만 기존 띠를 나눈다. 끝 벽은 연석과 무관하게 유지한다.
pub fn style_piece(piece: &mut RoadPiece, spans: &[(Vec2, RoadStyle)], width: f32, curb: f32) {
    let Some(&(_, initial)) = spans.first() else {
        return;
    };
    if spans.iter().all(|(_, s)| *s == initial) {
        for strip in &mut piece.strips {
            strip.surface = initial.surface;
        }
        if !initial.curb {
            piece.colliders.retain(|c| c.kind != ColliderKind::Curb);
        }
        return;
    }
    let center = &piece.centerline;
    // (선분 번호 + 분율)로 저장하면 직선 중간에서 재질이 바뀌어도 경계가 사라지지 않는다.
    let mut cuts = vec![(0.0, initial)];
    for &(pos, style) in spans.iter().skip(1) {
        if cuts.last().unwrap().1 == style {
            continue;
        }
        let mut best = (f32::INFINITY, 0.0);
        for (i, pair) in center.windows(2).enumerate() {
            let d = pair[1] - pair[0];
            let t = ((pos - pair[0]).dot(d) / d.length_squared()).clamp(0.0, 1.0);
            let error = pos.distance_squared(pair[0] + d * t);
            if error < best.0 {
                best = (error, i as f32 + t);
            }
        }
        cuts.push((best.1.max(cuts.last().unwrap().0), style));
    }
    cuts.push(((center.len() - 1) as f32, initial));
    let originals = std::mem::take(&mut piece.strips);
    let curb_height = piece
        .colliders
        .iter()
        .find(|c| c.kind == ColliderKind::Curb)
        .map(|c| c.height_m);
    piece.colliders.retain(|c| c.kind != ColliderKind::Curb);
    for pair in cuts.windows(2) {
        let ((a, style), (b, _)) = (pair[0], pair[1]);
        if b - a < 1e-5 {
            continue;
        }
        let slice = |line: &[Vec2]| {
            let sample = |v: f32| line[v.floor() as usize].lerp(line[v.ceil() as usize], v.fract());
            let mut out = vec![sample(a)];
            out.extend_from_slice(&line[a.floor() as usize + 1..b.ceil() as usize]);
            out.push(sample(b));
            out
        };
        for strip in &originals {
            piece.strips.push(Strip {
                kind: strip.kind,
                surface: style.surface,
                left: slice(&strip.left),
                right: slice(&strip.right),
            });
        }
        if style.curb
            && let Some(height_m) = curb_height
        {
            piece.colliders.extend(
                road_geom::curb_rects(&slice(center), width, curb)
                    .into_iter()
                    .map(|rect| super::course::Collider {
                        rect,
                        height_m,
                        kind: ColliderKind::Curb,
                    }),
            );
        }
    }
}

/// 흙·모래 노면만 별도 저장해 포장 코스는 물리 틱에서 탐색하지 않는다.
#[derive(Debug, Clone)]
pub struct SoftGround(Vec<([Vec2; 3], Vec2, Vec2, f32)>);

impl SoftGround {
    /// 실제 렌더링 띠에서 물리 판정용 사각형과 경계 상자를 추출한다.
    pub fn new(strips: &[Strip], areas: &[super::course::Area]) -> Self {
        let mut cells = Vec::new();
        let mut add = |q: [Vec2; 3], drag| {
            if (q[1] - q[0]).perp_dot(q[2] - q[0]).abs() > 1e-6 {
                cells.push((q, q[0].min(q[1]).min(q[2]), q[0].max(q[1]).max(q[2]), drag));
            }
        };
        for strip in strips
            .iter()
            .filter(|s| s.kind == StripKind::Road && s.surface.extra_resistance() > 0.0)
        {
            for (l, r) in strip.left.windows(2).zip(strip.right.windows(2)) {
                add([l[0], r[0], l[1]], strip.surface.extra_resistance());
                add([r[0], r[1], l[1]], strip.surface.extra_resistance());
            }
        }
        for area in areas.iter().filter(|a| a.surface.extra_resistance() > 0.) {
            for i in 0..area.boundary.len() {
                add(
                    [
                        area.center,
                        area.boundary[i],
                        area.boundary[(i + 1) % area.boundary.len()],
                    ],
                    area.surface.extra_resistance(),
                );
            }
        }
        Self(cells)
    }

    /// 후륜축이 실제 띠 안에 있을 때만 해당 저항을 반환한다.
    pub fn resistance(&self, p: Vec2) -> f32 {
        self.0
            .iter()
            .find_map(|(q, min, max, drag)| {
                (p.cmpge(*min).all()
                    && p.cmple(*max).all()
                    && building::point_in_triangle_2d(p, q[0], q[1], q[2]))
                .then_some(*drag)
            })
            .unwrap_or(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{map, road_geom::RoadSpec};

    /// 직선의 중간 OSM 노드가 필렛 단순화로 사라져도 재질·연석·주행 저항 경계는 유지한다.
    #[test]
    fn mixed_road_keeps_exact_surface_boundary_and_end_walls() {
        let spec = RoadSpec {
            width_m: 5.0,
            curb_thickness_m: 0.3,
            vehicle_min_radius_m: 5.0,
            arc_step_deg: 3.0,
        };
        let mut piece =
            map::road_piece(&[Vec2::ZERO, Vec2::X * 100.0], &spec, [true, true]).unwrap();
        let style = |name: &str| {
            RoadStyle::from_tags(
                "service",
                &BTreeMap::from([("surface".into(), name.into())]),
            )
        };
        style_piece(
            &mut piece,
            &[
                (Vec2::ZERO, style("asphalt")),
                (Vec2::X * 30., style("earth")),
                (Vec2::X * 60., style("sand")),
            ],
            5.,
            0.3,
        );
        let soft = SoftGround::new(&piece.strips, &[]);
        assert_eq!(soft.resistance(Vec2::X * 29.), 0.);
        assert!(soft.resistance(Vec2::X * 31.) > 0.);
        assert!(soft.resistance(Vec2::X * 61.) > soft.resistance(Vec2::X * 59.));
        assert_eq!(soft.resistance(Vec2::new(70., 4.)), 0.);
        assert_eq!(
            piece
                .colliders
                .iter()
                .filter(|c| c.kind == ColliderKind::Wall)
                .count(),
            2
        );
        assert!(
            piece
                .colliders
                .iter()
                .filter(|c| c.kind == ColliderKind::Curb)
                .all(|c| c.rect.center.x < 30.)
        );
    }

    /// 같은 평지에서 같은 가속 입력을 5초 유지했을 때 실제 차량 속도를 비교한다.
    #[test]
    fn same_throttle_drives_sand_slower_than_dirt_and_asphalt() {
        use crate::config::VehicleConfig;
        use crate::session::{DeviceTick, DriveCommand, DriveSession};
        use crate::vehicle::VehicleInput;
        let run = |surface| {
            let mut course =
                map::build_road_course("material", &[Vec2::ZERO, Vec2::Y * 200.], 5., vec![])
                    .unwrap();
            for strip in &mut course.strips {
                strip.surface = surface;
            }
            let mut drive = DriveSession::new(course, &VehicleConfig::default());
            for name in ["engine_toggle", "gear_drive"] {
                drive.enqueue(DriveCommand::parse(name).unwrap()).unwrap();
                drive.tick(&DeviceTick::default());
            }
            drive.set_manual_input(VehicleInput {
                throttle: 1.0,
                ..Default::default()
            });
            for _ in 0..320 {
                drive.tick(&DeviceTick::default());
            }
            drive.state().speed_mps()
        };
        let [sand, dirt, asphalt] = [Surface::Sand, Surface::Dirt, Surface::Asphalt].map(run);
        assert!(
            0.0 < sand && sand < dirt && dirt < asphalt,
            "{sand} {dirt} {asphalt}"
        );
    }

    /// 명시적인 연석 태그가 추정보다 우선인지 확인한다.
    #[test]
    fn mapped_kerb_overrides_inference() {
        let tags = BTreeMap::from([
            ("surface".into(), "sand".into()),
            ("kerb".into(), "raised".into()),
        ]);
        assert!(RoadStyle::from_tags("service", &tags).curb);
        assert_eq!(
            RoadStyle::from_tags("residential", &BTreeMap::new()).surface,
            Surface::Asphalt
        );
    }
}
