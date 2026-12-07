//! 경로 코스의 회전교차로(원형 도로, `junction=roundabout|circular`) 형상. 계획: `PLAN-roundabout.md`.
//!
//! 경로가 원형 way를 지나는 구간은 일반 교차로 대신 다음을 만든다. 형상 임시값은 모두 **실측이 아니다**.
//! - 원형 차로: 고리 노드로 맞춘 원(중심·반지름)에 코스 도로 폭의 닫힌 노면 띠. 안쪽 가장자리에 중앙 섬 연석 고리.
//! - 진입·진출구: 경로가 들어오고 나가는 팔의 도로 가장자리와 바깥 원을 모서리 원호로 잇는 입구 면과 연석.
//! - 다른 팔: 입구가 열린 입구와 겹치지 않고 곁가지가 경로 팔과 겹치지 않으면 곁가지(끝 벽)를 만들고, 아니면 막는다.
//! - 바깥 연석: 열린 입구 구간을 뺀 바깥 원.
//! - 안내선: 진입 팔 → 접선 원호 → 원형 차로 중심선(경로가 지나는 방향) → 접선 원호 → 진출 팔.

use std::collections::BTreeMap;
use std::f32::consts::TAU;

use glam::Vec2;

use super::super::course::{Area, Collider, ColliderKind, Strip, StripKind};
use super::super::map::{self, LatLon};
use super::super::osm_graph::OsmGraphWay;
use super::super::road_geom::{self, RoadSpec, right_of};
use super::{
    ARM_STRAIGHT_TOLERANCE_M, ARM_WALK_M, Graph, JunctionSettings, MIN_PIECE_LENGTH_M,
    TURN_RADIUS_FACTOR, trim,
};

/// 고리 노드가 맞춘 원에서 벗어나도 되는 거리(m). 반지름 × [`MAX_RADIUS_ERROR_RATIO`]가 더 크면 그 값을 쓴다. 임시값.
const MAX_RADIUS_ERROR_M: f32 = 2.0;
/// 고리 노드가 맞춘 원에서 벗어나도 되는 반지름 대비 비율. 임시값.
const MAX_RADIUS_ERROR_RATIO: f32 = 0.2;
/// 중앙 섬의 최소 반지름(m). 이보다 작으면 회전교차로로 만들지 않는다. 임시값.
const MIN_ISLAND_RADIUS_M: f32 = 1.0;
/// 입구 면을 원형 차로 쪽으로 겹쳐 들이는 거리(m). 노면 이음 틈을 막는다.
const MOUTH_OVERLAP_M: f32 = 0.05;
/// 이웃한 입구 사이에 남아야 하는 바깥 원 위 최소 길이(m). 임시값.
const OPENING_GAP_M: f32 = 0.5;
/// 입구 면이나 곁가지가 회전교차로 접합 범위에 더하는 여유(m).
const ZONE_MARGIN_M: f32 = 0.5;

/// 원형 way(`junction=roundabout|circular`)인지 판정한다.
pub(super) fn is_ring_way(way: &OsmGraphWay) -> bool {
    way.tags
        .get("junction")
        .is_some_and(|value| value == "roundabout" || value == "circular")
}

/// 경로가 원형 way를 따라 이동하는 구간마다 (들어간 경로 위치, 나온 경로 위치)를 찾는다.
pub(super) fn ring_spans(graph: &Graph, route: &[u64]) -> Vec<(usize, usize)> {
    let on_ring = |k: usize| {
        graph
            .way_between(route[k], route[k + 1])
            .is_some_and(is_ring_way)
    };
    let mut spans = Vec::new();
    let mut k = 0;
    while k + 1 < route.len() {
        if on_ring(k) {
            let start = k;
            while k + 1 < route.len() && on_ring(k) {
                k += 1;
            }
            spans.push((start, k));
        } else {
            k += 1;
        }
    }
    spans
}

/// 노드 `id`의 원형 way 이웃.
fn ring_neighbors(graph: &Graph, id: u64) -> Vec<u64> {
    graph.adjacent[&id]
        .iter()
        .filter(|(_, way)| is_ring_way(way))
        .map(|&(neighbor, _)| neighbor)
        .collect()
}

/// 노드 `start`에서 원형 way로만 이어진 고리를 차례대로 모은다. 모든 노드가 원형 이웃을 정확히 둘 가져야 한다.
pub(super) fn ring_nodes(graph: &Graph, start: u64) -> Result<Vec<u64>, String> {
    let not_closed = || format!("roundabout at node {start} is not a closed ring");
    let mut nodes = vec![start];
    let mut previous = start;
    let mut current = match ring_neighbors(graph, start)[..] {
        [first, _] => first,
        _ => return Err(not_closed()),
    };
    while current != start {
        let [a, b] = ring_neighbors(graph, current)[..] else {
            return Err(not_closed());
        };
        nodes.push(current);
        let next = if a == previous { b } else { a };
        previous = current;
        current = next;
        if nodes.len() > graph.pos.len() {
            return Err(not_closed());
        }
    }
    Ok(nodes)
}

/// 고리 노드를 이은 다각형의 넓이 중심과 노드까지의 평균 거리로 원을 맞춘다. 원에서 많이 벗어나면 오류다.
fn fit_circle(points: &[Vec2]) -> Result<(Vec2, f32), String> {
    let (mut area, mut moment) = (0.0f32, Vec2::ZERO);
    for k in 0..points.len() {
        let (a, b) = (points[k], points[(k + 1) % points.len()]);
        let cross = a.perp_dot(b);
        area += cross;
        moment += (a + b) * cross;
    }
    if area.abs() < 1.0e-3 {
        return Err("roundabout ring has no area".to_owned());
    }
    let center = moment / (3.0 * area);
    let radius = points.iter().map(|p| p.distance(center)).sum::<f32>() / points.len() as f32;
    let error = points
        .iter()
        .map(|p| (p.distance(center) - radius).abs())
        .fold(0.0f32, f32::max);
    let limit = MAX_RADIUS_ERROR_M.max(radius * MAX_RADIUS_ERROR_RATIO);
    if error > limit {
        return Err(format!(
            "roundabout is not round enough: a ring node is {error:.1} m off the {radius:.1} m circle (limit {limit:.1} m)"
        ));
    }
    Ok((center, radius))
}

/// 직선 `base + dir·t`에서 `normal` 쪽으로 `radius` 떨어진 원(중심 `base + normal·radius + dir·t`)이 중심 `center`·반지름
/// `ring`인 원에 바깥에서 접하는 t 가운데 큰 값(원에서 먼 쪽)을 구한다. 접할 수 없으면 `None`.
fn tangent_t(
    base: Vec2,
    dir: Vec2,
    normal: Vec2,
    radius: f32,
    center: Vec2,
    ring: f32,
) -> Option<f32> {
    let q = base + normal * radius - center;
    let b = q.dot(dir);
    let disc = b * b - q.length_squared() + (ring + radius).powi(2);
    (disc >= 0.0).then(|| -b + disc.sqrt())
}

/// `pivot` 중심 원 위에서 `from`부터 `to`까지 짧은 쪽으로 `step_rad` 이하 간격의 점(양끝 포함).
fn short_arc(pivot: Vec2, from: Vec2, to: Vec2, step_rad: f32) -> Vec<Vec2> {
    let sweep = (from - pivot).angle_to(to - pivot);
    let count = ((sweep.abs() / step_rad).ceil() as usize).max(1);
    (0..=count)
        .map(|n| pivot + Vec2::from_angle(sweep * n as f32 / count as f32).rotate(from - pivot))
        .collect()
}

/// 중심 `center`·반지름 `radius` 원 위에서 각 `start`부터 `sweep`(부호가 방향)만큼의 점(양끝 포함).
fn circle_arc(center: Vec2, radius: f32, start: f32, sweep: f32, step_rad: f32) -> Vec<Vec2> {
    let count = ((sweep.abs() / step_rad).ceil() as usize).max(1);
    (0..=count)
        .map(|n| center + Vec2::from_angle(start + sweep * n as f32 / count as f32) * radius)
        .collect()
}

/// 점 `p`의 원 중심 `center` 기준 각(rad).
fn angle_of(center: Vec2, p: Vec2) -> f32 {
    let v = p - center;
    v.y.atan2(v.x)
}

/// 선 `line`의 바깥쪽이 `outside` 방향인 연석 직사각형을 만든다.
fn curb_along(line: &[Vec2], outside: Vec2, thickness_m: f32) -> Vec<Collider> {
    let mut line = line.to_vec();
    line.dedup_by(|p, q| p.distance(*q) < 1.0e-4);
    if line.len() < 2 {
        return Vec::new();
    }
    let forward = line[1] - line[0];
    let side = if right_of(forward).dot(outside) > 0.0 {
        1.0
    } else {
        -1.0
    };
    road_geom::side_curb_rects(&line, 0.0, thickness_m, side)
        .into_iter()
        .map(|rect| Collider {
            rect,
            height_m: 0.25,
            kind: ColliderKind::Curb,
        })
        .collect()
}

/// 바깥 원 위 열린 구간: 각 `start`부터 반시계 증가 방향으로 `sweep`(rad, 양수).
#[derive(Debug, Clone, Copy)]
struct Opening {
    start: f32,
    sweep: f32,
}

impl Opening {
    /// 각 `a`·`b` 사이 두 원호 중 각 `inside`를 포함하는 쪽을 만든다.
    fn between(a: f32, b: f32, inside: f32) -> Self {
        let forward = (b - a).rem_euclid(TAU);
        if (inside - a).rem_euclid(TAU) <= forward {
            Self {
                start: a,
                sweep: forward,
            }
        } else {
            Self {
                start: b,
                sweep: TAU - forward,
            }
        }
    }

    /// 두 구간이 `gap_rad`보다 가까이 붙거나 겹치는지.
    fn touches(&self, other: &Opening, gap_rad: f32) -> bool {
        let starts_inside =
            |a: &Opening, b: &Opening| (b.start - a.start).rem_euclid(TAU) <= a.sweep + gap_rad;
        starts_inside(self, other) || starts_inside(other, self)
    }
}

/// 팔 하나의 입구 형상.
struct Mouth {
    /// 팔 노드(고리 위)에서 잘라 낼 거리(m). 도로 조각·곁가지는 여기서 시작한다.
    cut_m: f32,
    /// 입구 면.
    area: Area,
    /// 입구 양옆 연석(모서리 원호와 잘라 낸 곳까지의 곧은 가장자리).
    curbs: Vec<Collider>,
    /// 바깥 원 위 열린 구간.
    opening: Opening,
    /// 회전교차로 중심에서 입구 면 가장 먼 점까지의 거리(m).
    reach_m: f32,
}

/// 회전교차로 원과 도로 규격.
struct Ring {
    center: Vec2,
    /// 차로 중심선 반지름(m).
    radius: f32,
    spec: RoadSpec,
}

impl Ring {
    /// 노면 바깥 가장자리 반지름(m).
    fn outer(&self) -> f32 {
        self.radius + self.spec.width_m / 2.0
    }

    /// 원호 분할 각(rad).
    fn step(&self) -> f32 {
        self.spec.arc_step_deg.to_radians()
    }

    /// 고리 노드 `node`에서 바깥으로 나가는 팔(첫 점 `points[0]`이 고리 노드)의 입구를 만든다. `min_cut_m`보다 짧게 자르지 않는다.
    fn mouth(
        &self,
        node: u64,
        points: &[Vec2],
        corner_m: f32,
        min_cut_m: f32,
    ) -> Result<Mouth, String> {
        let a = points[0];
        let d = (points[1] - a).normalize();
        if d.dot(a - self.center) <= 0.0 {
            return Err(format!(
                "roundabout node {node}: a road leaves toward the island"
            ));
        }
        let half = self.spec.width_m / 2.0;
        let (outer, step) = (self.outer(), self.step());
        let no_tangent = || format!("roundabout node {node}: a road does not meet the ring");
        // 양쪽 가장자리마다 모서리 원호의 직선 접점 거리, 직선 접점, 원 접점.
        let mut sides = Vec::with_capacity(2);
        for normal in [right_of(d), -right_of(d)] {
            let base = a + normal * half;
            let t =
                tangent_t(base, d, normal, corner_m, self.center, outer).ok_or_else(no_tangent)?;
            let pivot = base + d * t + normal * corner_m;
            let on_ring = self.center + (pivot - self.center) * (outer / (outer + corner_m));
            sides.push((normal, t, base + d * t, pivot, on_ring));
        }
        let cut_m = sides
            .iter()
            .map(|s| s.1)
            .fold(min_cut_m, f32::max)
            .max(MIN_PIECE_LENGTH_M);
        // 잘라 낼 곳까지 팔이 곧아야 도로 조각이 입구 면과 맞는다.
        let length = road_geom::polyline_length(points);
        if length < cut_m + MIN_PIECE_LENGTH_M {
            return Err(format!(
                "roundabout node {node}: road is {length:.1} m, shorter than the {cut_m:.1} m entrance"
            ));
        }
        let check = cut_m + 0.5;
        let mut sample = 0.0;
        while sample <= check.min(length) {
            let (p, _) = road_geom::point_at_distance(points, sample).unwrap();
            if (p - a).perp_dot(d).abs() > ARM_STRAIGHT_TOLERANCE_M {
                return Err(format!(
                    "roundabout node {node}: road bends within {check:.1} m of the ring"
                ));
            }
            sample += 0.25;
        }
        // 오른쪽 가장자리 끝 → 오른쪽 모서리 원호 → 바깥 원(조금 안쪽) → 왼쪽 모서리 원호 → 왼쪽 가장자리 끝.
        let (right, left) = (&sides[0], &sides[1]);
        let mut boundary = vec![right.2 + d * (cut_m - right.1)];
        boundary.extend(short_arc(right.3, right.2, right.4, step));
        let (from, to) = (
            angle_of(self.center, right.4),
            angle_of(self.center, left.4),
        );
        let opening = Opening::between(from, to, angle_of(self.center, a));
        let toward = if (opening.start - from).abs() < 1.0e-6 {
            opening.sweep
        } else {
            -opening.sweep
        };
        boundary.extend(circle_arc(
            self.center,
            outer - MOUTH_OVERLAP_M,
            from,
            toward,
            step,
        ));
        boundary.extend(short_arc(left.3, left.4, left.2, step));
        boundary.push(left.2 + d * (cut_m - left.1));
        let mut curbs = Vec::new();
        for (normal, t, on_line, pivot, on_ring) in [right, left] {
            let mut line = vec![*on_line + d * (cut_m - t)];
            line.extend(short_arc(*pivot, *on_line, *on_ring, step));
            curbs.extend(curb_along(&line, *normal, self.spec.curb_thickness_m));
        }
        let area = star_area(boundary, a, d, cut_m).ok_or_else(|| {
            format!("roundabout node {node}: entrance surface is not star-shaped")
        })?;
        let reach_m = area
            .boundary
            .iter()
            .map(|p| p.distance(self.center))
            .fold(0.0f32, f32::max)
            + self.spec.curb_thickness_m;
        Ok(Mouth {
            cut_m,
            area,
            curbs,
            opening,
            reach_m,
        })
    }
}

/// 경계 `boundary`를 반시계로 맞추고, 팔 중심선 위에서 모든 경계점이 보이는 부채꼴 중심을 골라 면을 만든다.
fn star_area(mut boundary: Vec<Vec2>, a: Vec2, d: Vec2, cut_m: f32) -> Option<Area> {
    boundary.dedup_by(|p, q| p.distance(*q) < 1.0e-4);
    let signed: f32 = (0..boundary.len())
        .map(|k| boundary[k].perp_dot(boundary[(k + 1) % boundary.len()]))
        .sum();
    if signed < 0.0 {
        boundary.reverse();
    }
    let visibility = |c: Vec2| {
        (0..boundary.len())
            .map(|k| (boundary[k] - c).perp_dot(boundary[(k + 1) % boundary.len()] - c))
            .fold(f32::INFINITY, f32::min)
    };
    let (best, score) = (0..=16)
        .map(|n| a + d * (cut_m * n as f32 / 16.0))
        .map(|c| (c, visibility(c)))
        .max_by(|x, y| x.1.total_cmp(&y.1))?;
    (score > 0.0).then_some(Area {
        center: best,
        boundary,
    })
}

/// 회전교차로 하나의 생성 결과.
pub(super) struct RoundaboutBuild {
    /// 원 중심.
    pub center: Vec2,
    /// 이 회전교차로에 붙은 조각끼리 정당하게 맞닿을 수 있는 범위(중심에서의 반경, m).
    pub zone_radius_m: f32,
    /// 진입 고리 노드에서 앞 도로 조각 끝까지 잘라 낼 거리(m).
    pub entry_cut_m: f32,
    /// 진출 고리 노드에서 뒤 도로 조각 시작까지 잘라 낼 거리(m).
    pub exit_cut_m: f32,
    /// 원형 차로 노면 띠.
    pub strips: Vec<Strip>,
    /// 입구 면.
    pub areas: Vec<Area>,
    /// 바깥·중앙 섬·입구 연석.
    pub colliders: Vec<Collider>,
    /// 다른 팔 곁가지.
    pub stubs: Vec<map::RoadPiece>,
    /// 겹침 검사용 외곽(바깥 연석 원, 입구 면).
    pub outlines: Vec<Vec<Vec2>>,
    /// 진입 팔 접점부터 진출 팔 접점까지의 안내선.
    pub guide: Vec<Vec2>,
    /// 들어오는 방향(진입 팔을 따라 원 쪽).
    pub entry_dir: Vec2,
    /// 나가는 방향(진출 팔을 따라 바깥쪽).
    pub exit_dir: Vec2,
}

/// 경로 `route`의 원형 구간 `(entry, exit)`(경로 위치)으로 회전교차로를 만든다.
pub(super) fn build_roundabout(
    graph: &Graph,
    route: &[u64],
    (entry, exit): (usize, usize),
    origin: LatLon,
    spec: &RoadSpec,
    settings: &JunctionSettings,
) -> Result<RoundaboutBuild, String> {
    if entry == 0 || exit + 1 >= route.len() {
        return Err(
            "route starts or ends on a roundabout; place the pin on a road outside the ring"
                .to_owned(),
        );
    }
    let nodes = ring_nodes(graph, route[entry])?;
    let points: Vec<Vec2> = nodes.iter().map(|&n| graph.xy(n, origin)).collect();
    let (center, radius) = fit_circle(&points)?;
    let ring = Ring {
        center,
        radius,
        spec: *spec,
    };
    let half = spec.width_m / 2.0;
    let island = radius - half;
    if island < MIN_ISLAND_RADIUS_M {
        return Err(format!(
            "roundabout at node {} is too small: {radius:.1} m ring leaves a {island:.1} m island",
            route[entry]
        ));
    }
    let guide_radius = spec.vehicle_min_radius_m * TURN_RADIUS_FACTOR;
    if radius < guide_radius {
        return Err(format!(
            "roundabout at node {} is too tight: {radius:.1} m ring is below the {guide_radius:.1} m turning radius",
            route[entry]
        ));
    }
    // 경로가 도는 방향: 진입 노드에서 다음 고리 노드로 각이 늘면 +1.
    let turning = (graph.xy(route[entry], origin) - center)
        .angle_to(graph.xy(route[entry + 1], origin) - center)
        .signum();
    let tangent = |p: Vec2| right_of((p - center).normalize()) * turning;
    let arm_points = |node: u64, neighbor: u64| -> Vec<Vec2> {
        graph
            .walk(node, neighbor, ARM_WALK_M, origin)
            .into_iter()
            .map(|n| graph.xy(n, origin))
            .collect()
    };
    // 안내선 접선 원호: 팔 직선에서 회전 쪽으로 반경 `guide_radius` 원이 차로 중심 원에 바깥에서 접한다.
    let guide_fillet = |points: &[Vec2], entering: bool| -> Result<(f32, Vec<Vec2>), String> {
        let (a, d) = (points[0], (points[1] - points[0]).normalize());
        let heading = if entering { -d } else { d };
        let ring_heading = tangent(a);
        let turns_right = if entering {
            right_of(heading).dot(ring_heading) > 0.0
        } else {
            right_of(ring_heading).dot(heading) > 0.0
        };
        let normal = if turns_right {
            right_of(heading)
        } else {
            -right_of(heading)
        };
        let t = tangent_t(a, d, normal, guide_radius, center, radius)
            .ok_or_else(|| "roundabout guide does not meet the ring".to_owned())?;
        let on_line = a + d * t;
        let pivot = on_line + normal * guide_radius;
        let on_ring = center + (pivot - center) * (radius / (radius + guide_radius));
        let arc = if entering {
            short_arc(pivot, on_line, on_ring, ring.step())
        } else {
            short_arc(pivot, on_ring, on_line, ring.step())
        };
        Ok((t, arc))
    };
    let entry_points = arm_points(route[entry], route[entry - 1]);
    let exit_points = arm_points(route[exit], route[exit + 1]);
    let (entry_t, entry_arc) = guide_fillet(&entry_points, true)?;
    let (exit_t, exit_arc) = guide_fillet(&exit_points, false)?;
    let corner = settings.corner_radius_m;
    let entry_mouth = ring.mouth(route[entry], &entry_points, corner, entry_t)?;
    let exit_mouth = ring.mouth(route[exit], &exit_points, corner, exit_t)?;
    let gap = OPENING_GAP_M / ring.outer();
    if entry_mouth.opening.touches(&exit_mouth.opening, gap) {
        return Err(format!(
            "roundabout entrance at node {} and exit at node {} overlap",
            route[entry], route[exit]
        ));
    }
    let mut mouths = vec![entry_mouth, exit_mouth];
    // 경로가 쓰는 팔 근처(입구 다음 곁가지 길이만큼)의 외곽. 곁가지는 이것과 겹치면 막는다.
    let route_arm_outline = |points: &[Vec2], cut: f32| -> Option<Vec<Vec2>> {
        let length = road_geom::polyline_length(points);
        let end = (cut + settings.stub_length_m.max(MIN_PIECE_LENGTH_M)).min(length);
        let near = trim(points, cut, length - end).ok()?;
        map::road_piece(&near, spec, [false, false])
            .ok()
            .map(|p| p.outline)
    };
    let mut blocked: Vec<Vec<Vec2>> = [
        route_arm_outline(&entry_points, mouths[0].cut_m),
        route_arm_outline(&exit_points, mouths[1].cut_m),
    ]
    .into_iter()
    .flatten()
    .collect();
    let used = [
        (route[entry], route[entry - 1]),
        (route[exit], route[exit + 1]),
    ];
    let mut stubs = Vec::new();
    if settings.stub_length_m > 0.0 {
        for &node in &nodes {
            for &(neighbor, way) in &graph.adjacent[&node] {
                if is_ring_way(way) || used.contains(&(node, neighbor)) {
                    continue;
                }
                let points = arm_points(node, neighbor);
                let Ok(mouth) = ring.mouth(node, &points, corner, 0.0) else {
                    continue;
                };
                if mouths
                    .iter()
                    .any(|m| m.opening.touches(&mouth.opening, gap))
                {
                    continue;
                }
                let length = road_geom::polyline_length(&points);
                let end = (mouth.cut_m + settings.stub_length_m).min(length);
                let Ok(stub) = trim(&points, mouth.cut_m, length - end)
                    .and_then(|p| map::road_piece(&p, spec, [false, true]))
                else {
                    continue;
                };
                let disk = (center, ring.outer() + spec.curb_thickness_m);
                if blocked
                    .iter()
                    .any(|other| overlaps(&stub.outline, other, disk))
                {
                    continue;
                }
                blocked.push(stub.outline.clone());
                stubs.push(stub);
                mouths.push(mouth);
            }
        }
    }
    // 원형 차로 노면: 각이 늘어나는 방향의 닫힌 띠. 진행 방향 오른쪽이 바깥인지 확인해 좌우를 정한다.
    let count = ((TAU / ring.step()).ceil() as usize).max(12);
    let circle = |r: f32| circle_arc(center, r, 0.0, TAU, TAU / count as f32);
    // 각이 늘어나는 방향의 원에서 각 0 지점의 진행 방향은 +Y, 바깥은 +X다.
    let outward_is_right = right_of(Vec2::Y).dot(Vec2::X) > 0.0;
    let (inner_edge, outer_edge) = (circle(island), circle(ring.outer()));
    let strip = if outward_is_right {
        Strip {
            kind: StripKind::Road,
            left: inner_edge.clone(),
            right: outer_edge,
        }
    } else {
        Strip {
            kind: StripKind::Road,
            left: outer_edge,
            right: inner_edge.clone(),
        }
    };
    let mut colliders = Vec::new();
    // 중앙 섬 연석: 안쪽 가장자리에서 섬 쪽으로.
    colliders.extend(curb_along(
        &inner_edge,
        center - (inner_edge[0] + inner_edge[1]) / 2.0,
        spec.curb_thickness_m,
    ));
    // 바깥 연석: 열린 구간을 뺀 원호.
    let mut openings: Vec<Opening> = mouths.iter().map(|m| m.opening).collect();
    openings.sort_by(|a, b| a.start.rem_euclid(TAU).total_cmp(&b.start.rem_euclid(TAU)));
    for (k, opening) in openings.iter().enumerate() {
        let next = openings[(k + 1) % openings.len()];
        let start = opening.start + opening.sweep;
        let sweep = (next.start - start).rem_euclid(TAU);
        if sweep < 1.0e-4 {
            continue;
        }
        let arc = circle_arc(center, ring.outer(), start, sweep, ring.step());
        let outward = (arc[0] + arc[1]) / 2.0 - center;
        colliders.extend(curb_along(&arc, outward, spec.curb_thickness_m));
    }
    // 안내선: 진입 접선 원호 → 차로 중심 원(경로 방향) → 진출 접선 원호.
    let from = angle_of(center, *entry_arc.last().unwrap());
    let to = angle_of(center, exit_arc[0]);
    let sweep = turning * (turning * (to - from)).rem_euclid(TAU);
    let mut guide = entry_arc.clone();
    guide.extend(
        circle_arc(center, radius, from, sweep, ring.step())
            .into_iter()
            .skip(1),
    );
    guide.extend(exit_arc.iter().skip(1).copied());
    let zone_radius_m = mouths
        .iter()
        .map(|m| m.reach_m)
        .fold(ring.outer(), f32::max)
        + ZONE_MARGIN_M;
    let mut outlines = vec![circle(ring.outer() + spec.curb_thickness_m)];
    let mut areas = Vec::new();
    let (entry_cut_m, exit_cut_m) = (mouths[0].cut_m, mouths[1].cut_m);
    for mouth in mouths {
        outlines.push(mouth.area.boundary.clone());
        areas.push(mouth.area);
        colliders.extend(mouth.curbs);
    }
    Ok(RoundaboutBuild {
        center,
        zone_radius_m,
        entry_cut_m,
        exit_cut_m,
        strips: vec![strip],
        areas,
        colliders,
        stubs,
        outlines,
        guide,
        entry_dir: -(entry_points[1] - entry_points[0]).normalize(),
        exit_dir: (exit_points[1] - exit_points[0]).normalize(),
    })
}

/// 두 외곽이 원 `disk` 밖에서 겹치는지 검사한다(경계가 닿거나 한쪽 꼭짓점이 다른 쪽 안에 있음).
fn overlaps(a: &[Vec2], b: &[Vec2], disk: (Vec2, f32)) -> bool {
    let mut zones = BTreeMap::new();
    zones.insert(0, disk);
    let attached = std::iter::once(0).collect();
    let outlines = [
        super::Outline {
            polygon: a.to_vec(),
            attached: std::iter::once(0).collect(),
        },
        super::Outline {
            polygon: b.to_vec(),
            attached,
        },
    ];
    super::check_outline_overlaps(&outlines, &zones).is_err()
}
