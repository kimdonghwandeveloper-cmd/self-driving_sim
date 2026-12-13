//! 교차로 면 형상(Phase 4-2). 순수 기하 계산만 한다.
//!
//! 교차로 중심에서 뻗은 팔(진행 방향 단위 벡터와 반폭)을 각도순으로 정렬하고, 이웃한 두 팔 사이마다
//! 모서리를 만든다.
//! - 두 팔 사이 각 φ가 180°보다 작으면: 두 팔의 마주 보는 가장자리 선을 반경 r의 원호(모서리 원호)로 잇는다.
//!   원호 접점까지가 그 팔을 잘라 낼 최소 거리다. r은 모서리 반경이고, 앞 팔에 더 큰 값
//!   ([`ArmInput::ccw_corner_radius_m`])을 주면 그 값을 쓴다(경로가 꺾는 안쪽 모서리).
//! - φ가 180° 이상이면(곧은 길 옆에 붙은 T자의 반대쪽 등): 두 가장자리를 교차로 중심 둘레의 원호(반경 = 반폭)나
//!   직선으로 잇는다. 180°에 아주 가까우면(작은 쪽으로 1e-3 rad 안) 직선으로 잇는다.
//!
//! 각 팔의 잘라 낼 거리는 PLAN 기준 `다른 팔의 최대 반폭 + 모서리 반경`, 두 모서리 원호 접점 거리,
//! 팔마다 따로 준 최소 거리([`ArmInput::min_cut_m`]) 중 가장 큰 값이다.
//! 교차로 면은 중심에서 본 별 모양(star-shaped) 다각형이어야 하며, 부채꼴 삼각형으로 그린다.
//! 좌표는 지면 (x, z) m이고, 각도는 `atan2(z, x)`가 커지는 방향(수학적 반시계)으로 잰다.

use std::f32::consts::{PI, TAU};

use glam::Vec2;

/// 교차로 팔 하나.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArmInput {
    /// 교차로 중심에서 팔 쪽으로 향하는 단위 벡터.
    pub direction: Vec2,
    /// 팔 도로의 반폭(m).
    pub half_width_m: f32,
    /// 이 팔을 적어도 잘라 낼 거리(m). 경로가 교차로에서 꺾일 때 회전할 공간을 두는 데 쓴다. 0이면 제한이 없다.
    pub min_cut_m: f32,
    /// 이 팔과 반시계 방향 다음 팔 사이 모서리(180° 미만일 때) 원호 반경의 하한(m). 0이면 공통 모서리 반경을 쓴다.
    pub ccw_corner_radius_m: f32,
}

/// 교차로 면 생성 결과.
#[derive(Debug, Clone, PartialEq)]
pub struct JunctionShape {
    /// 입력 순서대로 각 팔을 중심에서 잘라 낼 거리(m). 팔 도로는 이 거리에서 시작한다.
    pub cut_m: Vec<f32>,
    /// 교차로 면 경계(반시계 순서, 닫힌 다각형의 꼭짓점). 노면 가장자리(반폭) 기준이다.
    pub boundary: Vec<Vec2>,
    /// 이웃한 팔 사이 모서리 경계선(반시계 진행). 연석을 이 선 바깥(진행 방향 왼쪽)에 둔다.
    pub corners: Vec<Vec<Vec2>>,
}

/// 벡터를 +90°(반시계) 돌린다.
fn ccw(v: Vec2) -> Vec2 {
    Vec2::new(-v.y, v.x)
}

/// 2차원 외적 `a × b`.
fn cross(a: Vec2, b: Vec2) -> f32 {
    a.x * b.y - a.y * b.x
}

/// 중심 `center`의 교차로 면을 만든다.
///
/// `corner_radius_m`은 모서리 원호 반경, `arc_step_deg`는 원호 분할 각도, `min_gap_deg`는 이웃한 팔 사이 최소 각이다.
/// 팔이 3개 미만이거나, 이웃한 팔 사이 각이 `min_gap_deg`보다 작거나, 면이 별 모양이 아니면 오류다.
pub fn junction_shape(
    center: Vec2,
    arms: &[ArmInput],
    corner_radius_m: f32,
    arc_step_deg: f32,
    min_gap_deg: f32,
) -> Result<JunctionShape, String> {
    if arms.len() < 3 {
        return Err(format!("junction at {center} has fewer than 3 arms"));
    }
    road_join_shape(center, arms, corner_radius_m, arc_step_deg, min_gap_deg)
}

/// 선택 경로와 무관하게 두 팔 이상의 도로 접속부를 만든다. 두 팔은 폭 전환·꺾인 이음에도 쓴다.
/// 레거시 교차로 함수의 세 팔 이상 계약은 유지한다.
pub fn road_join_shape(
    center: Vec2,
    arms: &[ArmInput],
    corner_radius_m: f32,
    arc_step_deg: f32,
    min_gap_deg: f32,
) -> Result<JunctionShape, String> {
    if arms.len() < 2 {
        return Err(format!("road join at {center} has fewer than 2 arms"));
    }
    if !center.is_finite()
        || !(arc_step_deg.is_finite() && arc_step_deg > 0.0 && arc_step_deg <= 45.0)
        || !(min_gap_deg.is_finite() && min_gap_deg > 0.0 && min_gap_deg <= 90.0)
        || arms.iter().any(|a| {
            !a.direction.is_finite()
                || (a.direction.length_squared() - 1.0).abs() > 1.0e-3
                || !(a.half_width_m.is_finite() && a.half_width_m > 0.0)
                || !(a.min_cut_m.is_finite() && a.min_cut_m >= 0.0)
                || !(a.ccw_corner_radius_m.is_finite() && a.ccw_corner_radius_m >= 0.0)
        })
    {
        return Err("invalid road join center, arm or angular settings".into());
    }
    if !(corner_radius_m.is_finite() && corner_radius_m > 0.0) {
        return Err(format!(
            "corner radius must be positive, got {corner_radius_m}"
        ));
    }
    let angle = |v: Vec2| v.y.atan2(v.x).rem_euclid(TAU);
    let mut order: Vec<usize> = (0..arms.len()).collect();
    order.sort_by(|&a, &b| angle(arms[a].direction).total_cmp(&angle(arms[b].direction)));
    let count = order.len();
    // PLAN 기준값: 다른 팔의 최대 반폭 + 모서리 반경.
    let (mut max1, mut max2) = (0.0f32, 0.0f32);
    for arm in arms {
        if arm.half_width_m > max1 {
            max2 = max1;
            max1 = arm.half_width_m;
        } else if arm.half_width_m > max2 {
            max2 = arm.half_width_m;
        }
    }
    let mut cut: Vec<f32> = arms
        .iter()
        .map(|arm| {
            let other = if (arm.half_width_m - max1).abs() < 1.0e-5 {
                max2
            } else {
                max1
            };
            (other + corner_radius_m).max(arm.min_cut_m)
        })
        .collect();
    let step = arc_step_deg.to_radians();
    // 모서리별 (앞 팔 위의 시작 거리, 원호/잇는 선, 뒤 팔 위의 끝 거리).
    let mut corner_paths = Vec::with_capacity(count);
    for k in 0..count {
        let (i, j) = (order[k], order[(k + 1) % count]);
        let (a, b) = (arms[i], arms[j]);
        let gap = (angle(b.direction) - angle(a.direction)).rem_euclid(TAU);
        if gap.to_degrees() < min_gap_deg {
            return Err(format!(
                "junction at ({:.1}, {:.1}): arms are only {:.0} deg apart (minimum {min_gap_deg} deg)",
                center.x,
                center.y,
                gap.to_degrees()
            ));
        }
        // 앞 팔의 반시계쪽 가장자리, 뒤 팔의 시계쪽 가장자리.
        let edge_a = ccw(a.direction) * a.half_width_m;
        let edge_b = -ccw(b.direction) * b.half_width_m;
        let path = if gap < PI - 1.0e-3 {
            // 두 가장자리 선의 교점 X = center + edge_a + a·s_a = center + edge_b + b·s_b.
            let rhs = edge_b - edge_a;
            let denom = cross(a.direction, b.direction);
            let s_a = cross(rhs, b.direction) / denom;
            let s_b = cross(rhs, a.direction) / denom;
            let x = center + edge_a + a.direction * s_a;
            let radius = corner_radius_m.max(a.ccw_corner_radius_m);
            let t = radius / (gap / 2.0).tan();
            let (t_a, t_b) = (x + a.direction * t, x + b.direction * t);
            let bisector = (a.direction + b.direction).normalize();
            let arc_center = x + bisector * (radius / (gap / 2.0).sin());
            let from = t_a - arc_center;
            let sweep = from.angle_to(t_b - arc_center);
            let pieces = (sweep.abs() / step).ceil().max(1.0) as usize;
            let arc: Vec<Vec2> = (0..=pieces)
                .map(|n| {
                    arc_center + Vec2::from_angle(sweep * n as f32 / pieces as f32).rotate(from)
                })
                .collect();
            cut[i] = cut[i].max(s_a + t);
            cut[j] = cut[j].max(s_b + t);
            arc
        } else {
            // 180° 이상: 중심 둘레(반폭 원호) 또는 직선으로 잇는다.
            let (p, q) = (center + edge_a, center + edge_b);
            // 반폭이 같으면 두 가장자리 사이 각은 φ - 180°다. 180°보다 조금 작은 φ(위 원호 조건의 허용 범위)는
            // 각을 0..360°로 감으면 거의 한 바퀴가 되어 중심을 도는 고리가 생기므로, 0 이하로 보고 직선으로 잇는다.
            let sweep = gap - PI;
            // 직선 이음의 폭 변화는 양쪽 입구 단면을 직접 이어 테이퍼로 만든다.
            // 중심의 같은 방사선 위에 서로 다른 폭 점을 세우면 넓이 0인 부채꼴이 생긴다.
            if sweep <= 1.0e-3 {
                Vec::new()
            } else if (a.half_width_m - b.half_width_m).abs() < 1.0e-4 {
                let from = edge_a;
                let pieces = (sweep / step).ceil().max(1.0) as usize;
                (0..=pieces)
                    .map(|n| {
                        center + Vec2::from_angle(sweep * n as f32 / pieces as f32).rotate(from)
                    })
                    .collect()
            } else {
                vec![p, q]
            }
        };
        corner_paths.push((i, j, path));
    }
    let mut boundary = Vec::with_capacity(count * 8);
    let mut corners = Vec::with_capacity(count);
    for (i, j, path) in corner_paths {
        let (a, b) = (arms[i], arms[j]);
        let start = center + a.direction * cut[i] + ccw(a.direction) * a.half_width_m;
        let end = center + b.direction * cut[j] - ccw(b.direction) * b.half_width_m;
        let mut line = vec![start];
        for point in path.into_iter().chain(std::iter::once(end)) {
            if line
                .last()
                .is_none_or(|last: &Vec2| last.distance(point) > 1.0e-4)
            {
                line.push(point);
            }
        }
        boundary.extend(line.iter().copied());
        corners.push(line);
    }
    // 같은 접점을 중복 저장하지 않아 CourseDef의 닫히지 않은 부채꼴 경계 계약을 지킨다.
    boundary.dedup_by(|a, b| a.distance(*b) <= 1.0e-4);
    while boundary.len() > 1 && boundary[0].distance(*boundary.last().unwrap()) <= 1.0e-4 {
        boundary.pop();
    }
    // 화면 로더와 동일하게 넓이가 0인 삼각형도 거부한다.
    let m = boundary.len();
    if m < 3 {
        return Err(format!(
            "junction at {center} has fewer than 3 boundary points"
        ));
    }
    for k in 0..m {
        let (p, q) = (boundary[k], boundary[(k + 1) % m]);
        if cross(p - center, q - center) <= 0.0 {
            return Err(format!(
                "junction at ({:.1}, {:.1}) is not star-shaped near ({:.1}, {:.1})",
                center.x, center.y, p.x, p.y
            ));
        }
    }
    Ok(JunctionShape {
        cut_m: cut,
        boundary,
        corners,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 각도(deg, 반시계)의 단위 벡터와 반폭 2 m인 팔을 만든다(최소 잘라 낼 거리 없음).
    fn arm(deg: f32) -> ArmInput {
        ArmInput {
            direction: Vec2::from_angle(deg.to_radians()),
            half_width_m: 2.0,
            min_cut_m: 0.0,
            ccw_corner_radius_m: 0.0,
        }
    }

    /// 십자 교차로: 모든 팔을 반폭 + 모서리 반경(2 + 3 = 5 m)에서 자르고, 모서리 원호 4개가 반경 3 m인지 확인한다.
    #[test]
    fn four_way_cut_and_corners() {
        let arms = [arm(0.0), arm(90.0), arm(180.0), arm(270.0)];
        let shape = junction_shape(Vec2::ZERO, &arms, 3.0, 3.0, 25.0).unwrap();
        for cut in &shape.cut_m {
            assert!((cut - 5.0).abs() < 1e-4, "{:?}", shape.cut_m);
        }
        assert_eq!(shape.corners.len(), 4);
        // 첫 모서리(0°~90° 사이) 원호 중심은 (5, 5), 원호 위 점은 중심에서 3 m.
        let corner = &shape.corners[0];
        for p in &corner[1..corner.len() - 1] {
            assert!((p.distance(Vec2::new(5.0, 5.0)) - 3.0).abs() < 1e-3, "{p}");
        }
    }

    /// T자 교차로: 직선 쪽 모서리(180°)는 중심 둘레 반폭 원호(직선과 같음)로 잇고, 곁가지 쪽은 원호로 잇는지 확인한다.
    #[test]
    fn three_way_straight_side_and_reflex() {
        let arms = [arm(0.0), arm(180.0), arm(270.0)];
        let shape = junction_shape(Vec2::ZERO, &arms, 3.0, 3.0, 25.0).unwrap();
        assert_eq!(shape.corners.len(), 3);
        // 0°→180° 모서리: 반시계쪽 가장자리 y = +2 직선 위.
        let straight = shape
            .corners
            .iter()
            .find(|c| c.iter().all(|p| (p.y - 2.0).abs() < 1e-3))
            .expect("straight side");
        assert!(straight.len() >= 2);
        // 곁가지(270°)는 5 m에서 자른다.
        assert!((shape.cut_m[2] - 5.0).abs() < 1e-4);
        // 200° 넘게 벌어진 Y자도 별 모양으로 만든다.
        let wide = [arm(0.0), arm(100.0), arm(160.0)];
        assert!(junction_shape(Vec2::ZERO, &wide, 3.0, 3.0, 25.0).is_ok());
    }

    /// 예각 교차로는 원호 접점까지 더 길게 자르고, 25°보다 좁은 팔 사이는 거부하는지 확인한다.
    #[test]
    fn acute_arms_cut_longer_and_narrow_rejected() {
        let acute = [arm(0.0), arm(40.0), arm(180.0)];
        let shape = junction_shape(Vec2::ZERO, &acute, 3.0, 3.0, 25.0).unwrap();
        assert!(
            shape.cut_m[0] > 5.0 && shape.cut_m[1] > 5.0,
            "{:?}",
            shape.cut_m
        );
        let narrow = [arm(0.0), arm(20.0), arm(180.0)];
        let error = junction_shape(Vec2::ZERO, &narrow, 3.0, 3.0, 25.0).unwrap_err();
        assert!(error.contains("apart"), "{error}");
        assert!(junction_shape(Vec2::ZERO, &[arm(0.0), arm(180.0)], 3.0, 3.0, 25.0).is_err());
    }

    /// 경계 점이 모두 유한하고, 중심에서 본 부채꼴 삼각형이 모두 반시계인지 확인한다.
    #[test]
    fn boundary_is_star_shaped() {
        for arms in [
            vec![arm(0.0), arm(90.0), arm(180.0), arm(270.0)],
            vec![arm(10.0), arm(130.0), arm(250.0)],
            vec![arm(0.0), arm(100.0), arm(160.0)],
        ] {
            let shape = junction_shape(Vec2::new(3.0, -4.0), &arms, 3.0, 3.0, 25.0).unwrap();
            let c = Vec2::new(3.0, -4.0);
            let b = &shape.boundary;
            assert!(b.iter().all(|p| p.is_finite()));
            for k in 0..b.len() {
                let (p, q) = (b[k], b[(k + 1) % b.len()]);
                assert!(cross(p - c, q - c) >= -1e-4);
            }
        }
    }

    /// 180°보다 아주 조금 작게(1e-3 rad 안) 벌어진 두 팔 사이를 중심 둘레 고리가 아닌 직선으로 잇는지 확인한다.
    /// 고리가 생기면 그 위에 연석이 놓여 직진하는 차가 교차로 한가운데서 막힌다(여수 교차로 12669768610).
    #[test]
    fn nearly_straight_side_has_no_ring() {
        let arms = [arm(0.0), arm(179.97), arm(270.0)];
        let shape = junction_shape(Vec2::ZERO, &arms, 3.0, 3.0, 25.0).unwrap();
        for corner in &shape.corners {
            for p in corner {
                assert!(p.length() > 2.5, "{p} in {corner:?}");
            }
        }
        let straight = shape
            .corners
            .iter()
            .find(|c| c[0].x > 0.0 && c[0].y > 0.0)
            .unwrap();
        assert_eq!(straight.len(), 2, "{straight:?}");
    }

    /// 팔마다 준 최소 잘라 낼 거리가 기본값보다 크면 그 팔만 그 거리에서 자르는지 확인한다.
    #[test]
    fn min_cut_lengthens_only_that_arm() {
        let mut arms = [arm(0.0), arm(90.0), arm(180.0), arm(270.0)];
        arms[1].min_cut_m = 8.0;
        let shape = junction_shape(Vec2::ZERO, &arms, 3.0, 3.0, 25.0).unwrap();
        assert!((shape.cut_m[1] - 8.0).abs() < 1e-4, "{:?}", shape.cut_m);
        for k in [0, 2, 3] {
            assert!((shape.cut_m[k] - 5.0).abs() < 1e-4, "{:?}", shape.cut_m);
        }
    }

    /// 앞 팔에 준 큰 모서리 반경은 그 팔과 반시계 다음 팔 사이 모서리에만 쓰이고, 두 팔을 원호 접점까지 자르는지 확인한다.
    #[test]
    fn wide_corner_uses_given_radius() {
        let mut arms = [arm(0.0), arm(90.0), arm(180.0), arm(270.0)];
        arms[0].ccw_corner_radius_m = 6.0;
        let shape = junction_shape(Vec2::ZERO, &arms, 3.0, 3.0, 25.0).unwrap();
        // 0°~90° 모서리: 가장자리 교점 (2, 2)에서 반경 6 원호, 중심 (8, 8), 접점은 중심에서 8 m.
        for p in &shape.corners[0][1..shape.corners[0].len() - 1] {
            assert!((p.distance(Vec2::new(8.0, 8.0)) - 6.0).abs() < 1e-3, "{p}");
        }
        assert!((shape.cut_m[0] - 8.0).abs() < 1e-3, "{:?}", shape.cut_m);
        assert!((shape.cut_m[1] - 8.0).abs() < 1e-3, "{:?}", shape.cut_m);
        assert!((shape.cut_m[2] - 5.0).abs() < 1e-4, "{:?}", shape.cut_m);
    }
    /// 회전·이동한 교차로도 성공을 반환했다면 실제 화면의 부채꼴 형상 검사를 통과해야 한다.
    #[test]
    fn successful_shapes_match_course_validation() {
        let mut successes = 0;
        for center in [Vec2::ZERO, Vec2::new(2000.0, 3000.0)] {
            for angle in (30..=150).step_by(5) {
                let arms = [arm(0.0), arm(angle as f32), arm(180.0), arm(270.0)];
                if let Ok(shape) = junction_shape(center, &arms, 3.0, 3.0, 25.0) {
                    let mut course = super::super::course::training_course();
                    course.areas = vec![super::super::course::Area {
                        surface: Default::default(),
                        center,
                        boundary: shape.boundary,
                    }];
                    course.validate().unwrap();
                    successes += 1;
                }
            }
        }
        assert!(successes > 30);
    }
}
