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
use super::{ARM_WALK_M, Graph, JunctionSettings, MIN_PIECE_LENGTH_M, TURN_RADIUS_FACTOR, trim};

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
/// 원형 차로 노면 폭의 하한(m). 코스 도로 폭이 이보다 좁아도 원형 차로는 이 폭으로 만든다. 임시값.
const ROUNDABOUT_MIN_WIDTH_M: f32 = 6.0;
/// 회전교차로 입구 모서리 원호 반경의 하한(m). 임시값.
const ROUNDABOUT_CORNER_RADIUS_M: f32 = 6.0;
/// 입구를 맞추려고 잘라 낼 곳을 옮기는 최대 횟수.
const MAX_CUT_STEPS: usize = 12;
/// 잘라 낼 곳을 옮길 때 더하는 여유(m).
const CUT_STEP_MARGIN_M: f32 = 0.05;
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
    /// 각 `a`·`b` 사이의 짧은 원호를 만든다.
    fn shorter(a: f32, b: f32) -> Self {
        let forward = (b - a).rem_euclid(TAU);
        if forward <= TAU / 2.0 {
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
    /// 입구 면(별 모양이면 하나, 아니면 삼각형들).
    areas: Vec<Area>,
    /// 겹침 검사용 입구 외곽(반시계).
    outline: Vec<Vec2>,
    /// 경로 팔이면 진행 순서의 안내선 접선 원호, 아니면 빈 목록.
    guide: Vec<Vec2>,
    /// 잘라 낸 곳의 팔 중심점과 바깥 방향.
    cut_pose: (Vec2, Vec2),
    /// 입구 양옆 가장자리(오른쪽, 왼쪽).
    edges: [MouthEdge; 2],
    /// 바깥 원 위 열린 구간.
    opening: Opening,
    /// 회전교차로 중심에서 입구 면 가장 먼 점까지의 거리(m).
    reach_m: f32,
}

/// 입구 한쪽 가장자리.
struct MouthEdge {
    /// 잘라 낸 곳의 도로 가장자리 점.
    corner: Vec2,
    /// 모서리 원호가 바깥 원에 닿는 점.
    on_ring: Vec2,
    /// 가장자리 연석(잘라 낸 곳부터 모서리 원호 끝까지).
    curbs: Vec<Collider>,
}

/// 회전교차로 원과 도로 규격.
struct Ring {
    center: Vec2,
    /// 차로 중심선 반지름(m).
    radius: f32,
    /// 진입·진출 팔의 도로 규격(폭은 코스 도로 폭).
    spec: RoadSpec,
    /// 원형 차로 노면 반폭(m).
    half_width: f32,
}

impl Ring {
    /// 노면 바깥 가장자리 반지름(m).
    fn outer(&self) -> f32 {
        self.radius + self.half_width
    }

    /// 원호 분할 각(rad).
    fn step(&self) -> f32 {
        self.spec.arc_step_deg.to_radians()
    }

    /// 고리 노드 `node`에서 바깥으로 나가는 팔(첫 점 `points[0]`이 고리 노드)의 입구를 만든다.
    ///
    /// 팔을 잘라 낼 곳(`cut_m`)의 점과 진행 방향으로 그은 직선을 입구의 팔 중심선으로 본다. 고리 노드부터 그곳까지의 팔
    /// 형상은 입구 면으로 대신하므로 고리 근처에서 휘어 들어오는 팔도 받는다. 모서리 원호(그리고 `guide`가 있으면 안내선
    /// 접선 원호)가 직선에 닿는 곳이 모두 잘라 낼 곳 안쪽이 되도록 잘라 낼 곳을 바깥으로 옮긴다.
    fn mouth(
        &self,
        node: u64,
        points: &[Vec2],
        corner_m: f32,
        guide: Option<GuideSpec>,
    ) -> Result<Mouth, String> {
        let half = self.spec.width_m / 2.0;
        let (outer, step) = (self.outer(), self.step());
        let length = road_geom::polyline_length(points);
        let no_tangent = || format!("roundabout node {node}: a road does not meet the ring");
        let mut cut_m = MIN_PIECE_LENGTH_M;
        for _ in 0..MAX_CUT_STEPS {
            if length < cut_m + MIN_PIECE_LENGTH_M {
                return Err(format!(
                    "roundabout node {node}: road is {length:.1} m, shorter than the {cut_m:.1} m entrance"
                ));
            }
            let (p, d) = road_geom::point_at_distance(points, cut_m).ok_or_else(no_tangent)?;
            if d.dot(p - self.center) <= 0.0 {
                return Err(format!(
                    "roundabout node {node}: a road heads toward the island"
                ));
            }
            // 양쪽 가장자리마다 (바깥 방향, 직선 접점의 직선 위치 s(잘라 낼 곳 기준), 직선 접점, 원호 중심, 원 접점).
            let mut sides = Vec::with_capacity(2);
            for normal in [right_of(d), -right_of(d)] {
                let base = p + normal * half;
                let s = tangent_t(base, d, normal, corner_m, self.center, outer)
                    .ok_or_else(no_tangent)?;
                let pivot = base + d * s + normal * corner_m;
                let on_ring = self.center + (pivot - self.center) * (outer / (outer + corner_m));
                sides.push((normal, s, base + d * s, pivot, on_ring));
            }
            let guide_arc = guide
                .map(|g| self.guide_fillet(p, d, g).ok_or_else(no_tangent))
                .transpose()?;
            let need = sides
                .iter()
                .map(|side| side.1)
                .chain(guide_arc.as_ref().map(|arc| arc.0))
                .fold(f32::NEG_INFINITY, f32::max);
            if need > 1.0e-3 {
                cut_m += need + CUT_STEP_MARGIN_M;
                continue;
            }
            // 오른쪽 가장자리 끝 → 오른쪽 모서리 원호 → 바깥 원(조금 안쪽) → 왼쪽 모서리 원호 → 왼쪽 가장자리 끝.
            let (right, left) = (&sides[0], &sides[1]);
            let opening = Opening::shorter(
                angle_of(self.center, right.4),
                angle_of(self.center, left.4),
            );
            let from = angle_of(self.center, right.4);
            let toward = if (opening.start - from).abs() < 1.0e-6 {
                opening.sweep
            } else {
                -opening.sweep
            };
            let mut boundary = vec![p + right.0 * half];
            boundary.extend(short_arc(right.3, right.2, right.4, step));
            boundary.extend(circle_arc(
                self.center,
                outer - MOUTH_OVERLAP_M,
                from,
                toward,
                step,
            ));
            boundary.extend(short_arc(left.3, left.4, left.2, step));
            boundary.push(p + left.0 * half);
            let edge = |(normal, _, on_line, pivot, on_ring): &(Vec2, f32, Vec2, Vec2, Vec2)| {
                let mut line = vec![p + *normal * half];
                line.extend(short_arc(*pivot, *on_line, *on_ring, step));
                MouthEdge {
                    corner: p + *normal * half,
                    on_ring: *on_ring,
                    curbs: curb_along(&line, *normal, self.spec.curb_thickness_m),
                }
            };
            let edges = [edge(right), edge(left)];
            let boundary = counter_clockwise(boundary);
            let areas = star_area(&boundary, p, d, self.center)
                .map(|area| vec![area])
                .or_else(|| triangulate(&boundary))
                .ok_or_else(|| {
                    format!("roundabout node {node}: entrance surface cannot be filled")
                })?;
            let reach_m = boundary
                .iter()
                .map(|q| q.distance(self.center))
                .fold(0.0f32, f32::max)
                + self.spec.curb_thickness_m;
            return Ok(Mouth {
                cut_m,
                areas,
                outline: boundary,
                edges,
                opening,
                reach_m,
                guide: guide_arc.map(|arc| arc.1).unwrap_or_default(),
                cut_pose: (p, d),
            });
        }
        Err(format!(
            "roundabout node {node}: entrance does not fit the road"
        ))
    }

    /// 잘라 낼 곳 `p`·바깥 방향 `d` 직선에서 차로 중심 원으로 들어가거나(진입) 나오는(진출) 안내선 접선 원호를 만든다.
    ///
    /// 반환값은 (직선 접점의 직선 위치 s(잘라 낼 곳 기준), 진행 순서의 원호 점). 접할 수 없으면 `None`.
    fn guide_fillet(&self, p: Vec2, d: Vec2, g: GuideSpec) -> Option<(f32, Vec<Vec2>)> {
        let heading = if g.entering { -d } else { d };
        let ring_heading = right_of((p - self.center).normalize()) * g.turning;
        let turns_right = if g.entering {
            right_of(heading).dot(ring_heading) > 0.0
        } else {
            right_of(ring_heading).dot(heading) > 0.0
        };
        let normal = if turns_right {
            right_of(heading)
        } else {
            -right_of(heading)
        };
        let s = tangent_t(p, d, normal, g.radius, self.center, self.radius)?;
        let on_line = p + d * s;
        let pivot = on_line + normal * g.radius;
        let on_ring =
            self.center + (pivot - self.center) * (self.radius / (self.radius + g.radius));
        let arc = if g.entering {
            short_arc(pivot, on_line, on_ring, self.step())
        } else {
            short_arc(pivot, on_ring, on_line, self.step())
        };
        Some((s, arc))
    }
}

/// 경로 팔의 안내선 접선 원호 조건.
#[derive(Debug, Clone, Copy)]
struct GuideSpec {
    /// 접선 원호 반경(m).
    radius: f32,
    /// 원형 차로에서 경로가 도는 방향(각이 늘면 +1).
    turning: f32,
    /// 진입 팔이면 `true`, 진출 팔이면 `false`.
    entering: bool,
}

/// 다각형 꼭짓점의 겹친 점을 지우고 반시계 순서로 맞춘다.
fn counter_clockwise(mut boundary: Vec<Vec2>) -> Vec<Vec2> {
    boundary.dedup_by(|p, q| p.distance(*q) < 1.0e-4);
    while boundary.len() > 1 && boundary[0].distance(*boundary.last().unwrap()) < 1.0e-4 {
        boundary.pop();
    }
    if signed_area(&boundary) < 0.0 {
        boundary.reverse();
    }
    boundary
}

/// 다각형 넓이의 두 배(반시계면 양수).
fn signed_area(polygon: &[Vec2]) -> f32 {
    (0..polygon.len())
        .map(|k| polygon[k].perp_dot(polygon[(k + 1) % polygon.len()]))
        .sum()
}

/// 반시계 경계 `boundary`에서 모든 경계점이 보이는 부채꼴 중심을 팔 중심선(잘라 낼 곳 `p`에서 원 중심 쪽) 위에서 고른다.
fn star_area(boundary: &[Vec2], p: Vec2, d: Vec2, center: Vec2) -> Option<Area> {
    let visibility = |c: Vec2| {
        (0..boundary.len())
            .map(|k| (boundary[k] - c).perp_dot(boundary[(k + 1) % boundary.len()] - c))
            .fold(f32::INFINITY, f32::min)
    };
    let depth = (p - center).dot(d).max(0.0);
    let (best, score) = (0..=24)
        .map(|n| p - d * (depth * n as f32 / 24.0))
        .map(|c| (c, visibility(c)))
        .max_by(|x, y| x.1.total_cmp(&y.1))?;
    (score > 0.0).then(|| Area {
        surface: Default::default(),
        center: best,
        boundary: boundary.to_vec(),
    })
}

/// 반시계 단순 다각형을 귀 자르기로 삼각형 면들로 나눈다. 나눌 수 없으면 `None`.
fn triangulate(boundary: &[Vec2]) -> Option<Vec<Area>> {
    let mut rest: Vec<Vec2> = boundary.to_vec();
    let mut areas = Vec::new();
    while rest.len() > 3 {
        let n = rest.len();
        let ear = (0..n).find(|&k| {
            let (a, b, c) = (rest[(k + n - 1) % n], rest[k], rest[(k + 1) % n]);
            (b - a).perp_dot(c - b) > 1.0e-6
                && rest.iter().all(|&q| {
                    q == a
                        || q == b
                        || q == c
                        || !((b - a).perp_dot(q - a) >= 0.0
                            && (c - b).perp_dot(q - b) >= 0.0
                            && (a - c).perp_dot(q - c) >= 0.0)
                })
        })?;
        let (a, b, c) = (rest[(ear + n - 1) % n], rest[ear], rest[(ear + 1) % n]);
        areas.push(Area {
            center: (a + b + c) / 3.0,
            surface: Default::default(),
            boundary: vec![a, b, c],
        });
        rest.remove(ear);
    }
    if signed_area(&rest) > 1.0e-6 {
        areas.push(Area {
            center: (rest[0] + rest[1] + rest[2]) / 3.0,
            surface: Default::default(),
            boundary: rest,
        });
    }
    Some(areas)
}

/// 바깥 원 위에서 붙은 두 입구 `a`·`b`를 하나로 잇는다.
///
/// 서로 마주 보는 가장자리의 모서리 연석을 없애고, 두 가장자리 끝을 곧은 연석(갈림 섬 가장자리)으로 이으며, 그 사이와
/// 원 사이를 노면으로 채운다. 반환값은 (채운 면, 외곽, 두 입구 사이 바깥 원 위 열린 구간).
fn merge_mouths(
    ring: &Ring,
    a: &mut Mouth,
    b: &mut Mouth,
) -> Result<(Vec<Area>, Vec<Vec2>, Opening), String> {
    let mid = |m: &Mouth| m.opening.start + m.opening.sweep / 2.0;
    let facing = |m: &Mouth, other: f32| -> usize {
        let gap = |e: &MouthEdge| {
            let d = (angle_of(ring.center, e.on_ring) - other).rem_euclid(TAU);
            d.min(TAU - d)
        };
        if gap(&m.edges[0]) <= gap(&m.edges[1]) {
            0
        } else {
            1
        }
    };
    let (ka, kb) = (facing(a, mid(b)), facing(b, mid(a)));
    a.edges[ka].curbs.clear();
    b.edges[kb].curbs.clear();
    let (ca, cb) = (a.edges[ka].corner, b.edges[kb].corner);
    // 갈림 섬 가장자리: 원 중심에서 먼 쪽이 바깥.
    let outward = (ca + cb) / 2.0 - ring.center;
    let island_curb = curb_along(&[ca, cb], outward, ring.spec.curb_thickness_m);
    a.edges[ka].curbs = island_curb;
    let (from, to) = (
        angle_of(ring.center, b.edges[kb].on_ring),
        angle_of(ring.center, a.edges[ka].on_ring),
    );
    let span = Opening::shorter(from, to);
    let sweep = if (span.start - from).abs() < 1.0e-6 {
        span.sweep
    } else {
        -span.sweep
    };
    let mut boundary = vec![ca, cb];
    boundary.extend(circle_arc(
        ring.center,
        ring.outer() - MOUTH_OVERLAP_M,
        from,
        sweep,
        ring.step(),
    ));
    let boundary = counter_clockwise(boundary);
    let areas = triangulate(&boundary)
        .ok_or_else(|| "roundabout merged entrance cannot be filled".to_owned())?;
    Ok((areas, boundary, span))
}

/// 진입 팔 잘라 낸 곳 `(p, d)`에서 진출 팔 잘라 낸 곳으로 두 팔 직선의 교점을 모서리로 하는 회전 원호 안내선을 만든다.
/// 두 팔이 거의 나란하면 `None`.
fn direct_guide((pe, de): (Vec2, Vec2), (px, dx): (Vec2, Vec2)) -> Option<Vec<Vec2>> {
    let denom = de.perp_dot(dx);
    if denom.abs() < 1.0e-3 {
        return None;
    }
    // pe + de·s = px + dx·t
    let s = (px - pe).perp_dot(dx) / denom;
    let corner = pe + de * s;
    let mut out = vec![pe];
    out.extend(super::crossing_guide(pe, pe + de, corner, &[px, px + dx]));
    Some(out)
}

/// 겹치거나 붙은 열린 구간을 합쳐 시작각 순서로 돌려준다.
fn merge_openings(mut openings: Vec<Opening>) -> Vec<Opening> {
    openings.sort_by(|a, b| a.start.rem_euclid(TAU).total_cmp(&b.start.rem_euclid(TAU)));
    let mut merged: Vec<Opening> = Vec::new();
    for opening in openings {
        let opening = Opening {
            start: opening.start.rem_euclid(TAU),
            sweep: opening.sweep,
        };
        match merged.last_mut() {
            Some(last) if opening.start <= last.start + last.sweep => {
                last.sweep = last.sweep.max(opening.start + opening.sweep - last.start);
            }
            _ => merged.push(opening),
        }
    }
    // 마지막 구간이 0°를 넘어 첫 구간과 겹치면 합친다.
    if merged.len() > 1 {
        let (first, last) = (merged[0], *merged.last().unwrap());
        if last.start + last.sweep >= first.start + TAU {
            let end = (first.start + TAU + first.sweep).max(last.start + last.sweep);
            merged[0] = Opening {
                start: last.start,
                sweep: end - last.start,
            };
            merged.pop();
        }
    }
    merged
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
    /// 진입 뒤 나갈 수 있는 출구를 차례로 센 진출 출구 번호(1부터).
    pub exit_number: u8,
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
    let style = super::super::road_surface::RoadStyle::junction(
        nodes
            .iter()
            .zip(nodes.iter().cycle().skip(1))
            .map(|(&a, &b)| {
                let way = graph.way_between(a, b).expect("validated ring edge");
                super::super::road_surface::RoadStyle::from_tags(
                    way.highway().unwrap_or(""),
                    &way.tags,
                )
            }),
    );
    let points: Vec<Vec2> = nodes.iter().map(|&n| graph.xy(n, origin)).collect();
    let (center, radius) = fit_circle(&points)?;
    let ring = Ring {
        center,
        radius,
        spec: *spec,
        half_width: spec.width_m.max(ROUNDABOUT_MIN_WIDTH_M) / 2.0,
    };
    let island = radius - ring.half_width;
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
    let arm_points = |node: u64, neighbor: u64| -> Vec<Vec2> {
        graph
            .walk(node, neighbor, ARM_WALK_M, origin)
            .into_iter()
            .map(|n| graph.xy(n, origin))
            .collect()
    };
    let entry_points = arm_points(route[entry], route[entry - 1]);
    let exit_points = arm_points(route[exit], route[exit + 1]);
    // 회전교차로 입구 모서리는 일반 교차로보다 크게 둔다(우회전으로 드나들 때 안쪽 모서리를 덜 밟게).
    let corner = settings.corner_radius_m.max(ROUNDABOUT_CORNER_RADIUS_M);
    // 안내선 접선 원호: 팔 직선에서 회전 쪽으로 반경 `guide_radius` 원이 차로 중심 원에 바깥에서 접한다.
    let guide = |entering: bool| GuideSpec {
        radius: guide_radius,
        turning,
        entering,
    };
    let entry_mouth = ring.mouth(route[entry], &entry_points, corner, Some(guide(true)))?;
    let exit_mouth = ring.mouth(route[exit], &exit_points, corner, Some(guide(false)))?;
    let gap = OPENING_GAP_M / ring.outer();
    let (mut entry_mouth, mut exit_mouth) = (entry_mouth, exit_mouth);
    // 진입구와 진출구가 붙어 있으면(짝지은 일방통행 진입·진출로) 하나의 입구로 잇는다.
    let mut merged_areas = Vec::new();
    let mut merged_outlines = Vec::new();
    let mut extra_openings = Vec::new();
    let adjacent = entry_mouth.opening.touches(&exit_mouth.opening, gap);
    if adjacent {
        let (areas, outline, span) = merge_mouths(&ring, &mut entry_mouth, &mut exit_mouth)
            .map_err(|e| {
                format!(
                    "{e} (entrance at node {}, exit at node {})",
                    route[entry], route[exit]
                )
            })?;
        merged_areas = areas;
        merged_outlines.push(outline);
        extra_openings.push(span);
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
                let Ok(mouth) = ring.mouth(node, &points, corner, None) else {
                    continue;
                };
                if mouths
                    .iter()
                    .map(|m| m.opening)
                    .chain(extra_openings.iter().copied())
                    .any(|o| o.touches(&mouth.opening, gap))
                {
                    continue;
                }
                let length = road_geom::polyline_length(&points);
                let end = (mouth.cut_m + settings.stub_length_m).min(length);
                let Ok(mut stub) = trim(&points, mouth.cut_m, length - end)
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
                let arm_style = super::super::road_surface::RoadStyle::from_tags(
                    way.highway().unwrap_or(""),
                    &way.tags,
                );
                super::super::road_surface::style_piece(
                    &mut stub,
                    &[(points[0], arm_style)],
                    spec.width_m,
                    spec.curb_thickness_m,
                );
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
            surface: style.surface,
            right: outer_edge,
        }
    } else {
        Strip {
            kind: StripKind::Road,
            left: outer_edge,
            right: inner_edge.clone(),
            surface: style.surface,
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
    let openings = merge_openings(
        mouths
            .iter()
            .map(|m| m.opening)
            .chain(extra_openings)
            .collect(),
    );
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
    // 바로 다음 진출구로 나가는 붙은 입구는 원을 돌지 않고 합친 입구를 가로지르는 회전 원호로 잇는다.
    let direct = (adjacent && exit - entry < nodes.len() / 2)
        .then(|| direct_guide(mouths[0].cut_pose, mouths[1].cut_pose))
        .flatten();
    let (entry_arc, exit_arc) = (mouths[0].guide.clone(), mouths[1].guide.clone());
    let from = angle_of(center, *entry_arc.last().unwrap());
    let to = angle_of(center, exit_arc[0]);
    let sweep = turning * (turning * (to - from)).rem_euclid(TAU);
    let mut guide = entry_arc;
    guide.extend(
        circle_arc(center, radius, from, sweep, ring.step())
            .into_iter()
            .skip(1),
    );
    guide.extend(exit_arc.iter().skip(1).copied());
    if let Some(direct) = direct {
        guide = direct;
    }
    let zone_radius_m = mouths
        .iter()
        .map(|m| m.reach_m)
        .fold(ring.outer(), f32::max)
        + ZONE_MARGIN_M;
    let mut outlines = vec![circle(ring.outer() + spec.curb_thickness_m)];
    let mut areas = Vec::new();
    let (entry_cut_m, exit_cut_m) = (mouths[0].cut_m, mouths[1].cut_m);
    for mouth in mouths {
        outlines.push(mouth.outline);
        areas.extend(mouth.areas);
        for edge in mouth.edges {
            colliders.extend(edge.curbs);
        }
    }
    areas.extend(merged_areas);
    for area in &mut areas {
        area.surface = style.surface;
    }
    if !style.curb {
        colliders.retain(|c| c.kind != ColliderKind::Curb);
    }
    outlines.extend(merged_outlines);
    // 출구 번호: 진입 다음 고리 노드부터 진출 노드까지, 고리에서 나가는 방향으로 다닐 수 있는 팔을 센다.
    let can_leave = |node: u64, neighbor: u64, way: &OsmGraphWay| {
        let at = |id: u64| way.nodes.iter().position(|n| n.id == id);
        let forward = at(neighbor) > at(node);
        match super::travel(way) {
            super::Travel::Both => true,
            super::Travel::Forward => forward,
            super::Travel::Backward => !forward,
            super::Travel::Closed => false,
        }
    };
    let exit_number = route[entry + 1..=exit]
        .iter()
        .map(|&node| {
            graph.adjacent[&node]
                .iter()
                .filter(|&&(neighbor, way)| !is_ring_way(way) && can_leave(node, neighbor, way))
                .count()
        })
        .sum::<usize>()
        .clamp(1, u8::MAX as usize) as u8;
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
        entry_dir: -road_geom::point_at_distance(&entry_points, entry_cut_m)
            .map_or(Vec2::ZERO, |(_, d)| d),
        exit_dir: road_geom::point_at_distance(&exit_points, exit_cut_m)
            .map_or(Vec2::ZERO, |(_, d)| d),
        exit_number,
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
