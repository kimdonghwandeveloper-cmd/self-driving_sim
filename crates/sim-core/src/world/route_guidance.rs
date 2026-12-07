//! 확정된 주행 경로에서 화면 표시용 거리와 회전 정보를 만든다.

use glam::Vec2;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RouteGuidance {
    pub points: Vec<Vec2>,
    pub distances_m: Vec<f32>,
    pub turns: Vec<RouteTurn>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RouteTurn {
    pub point: Vec2,
    pub distance_m: f32,
    pub kind: TurnKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnKind {
    Straight,
    Left,
    Right,
    UTurn,
    /// 회전교차로. `exit`는 진입 뒤 나갈 수 있는 출구를 차례로 센 진출 출구 번호(1부터).
    Roundabout {
        exit: u8,
    },
}

/// 교차로 통과 구간과 연결된 도로의 진행 방향. 인덱스는 확정 안내선 기준이다.
pub(crate) struct Crossing {
    pub first: usize,
    pub last: usize,
    pub center: Vec2,
    pub entry: Vec2,
    pub exit: Vec2,
    /// 회전교차로면 진출 출구 번호(1부터).
    pub roundabout_exit: Option<u8>,
}

impl RouteGuidance {
    /// 안내선을 그대로 보존하고, 각 교차로 중심에 가장 가까운 통과 구간의 점에 회전을 붙인다.
    pub(crate) fn new(points: &[Vec2], crossings: &[Crossing]) -> Self {
        let mut distances_m = Vec::with_capacity(points.len());
        if !points.is_empty() {
            distances_m.push(0.0);
        }
        for pair in points.windows(2) {
            distances_m.push(distances_m.last().unwrap() + pair[0].distance(pair[1]));
        }
        let turns = crossings
            .iter()
            .map(|crossing| {
                let index = (crossing.first..=crossing.last)
                    .min_by(|&a, &b| {
                        points[a]
                            .distance_squared(crossing.center)
                            .total_cmp(&points[b].distance_squared(crossing.center))
                    })
                    .expect("crossing includes at least one guide point");
                RouteTurn {
                    point: points[index],
                    distance_m: distances_m[index],
                    kind: crossing.roundabout_exit.map_or_else(
                        || turn_kind(crossing.entry, crossing.exit),
                        |exit| TurnKind::Roundabout { exit },
                    ),
                }
            })
            .collect();
        Self {
            points: points.to_vec(),
            distances_m,
            turns,
        }
    }
}

/// +X가 동쪽이고 +Z가 남쪽인 지면 좌표에서 회전 방향을 분류한다.
fn turn_kind(entry: Vec2, exit: Vec2) -> TurnKind {
    let angle = entry.perp_dot(exit).atan2(entry.dot(exit)).to_degrees();
    if angle.abs() >= 150.0 {
        TurnKind::UTurn
    } else if angle.abs() < 30.0 {
        TurnKind::Straight
    } else if angle > 0.0 {
        TurnKind::Right
    } else {
        TurnKind::Left
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 북쪽으로 들어가는 차량 기준 좌·우와 직진·유턴을 확인한다.
    #[test]
    fn classifies_turns_in_world_coordinates() {
        let north = -Vec2::Y;
        assert_eq!(turn_kind(north, north), TurnKind::Straight);
        assert_eq!(turn_kind(north, Vec2::X), TurnKind::Right);
        assert_eq!(turn_kind(north, -Vec2::X), TurnKind::Left);
        assert_eq!(turn_kind(north, Vec2::Y), TurnKind::UTurn);
    }

    /// 같은 위치를 두 번 지나도 해당 교차로 통과 구간의 누적 거리를 사용한다.
    #[test]
    fn crossing_distance_tracks_the_correct_visit() {
        let points = [Vec2::ZERO, Vec2::X, Vec2::ZERO, Vec2::Y];
        let guide = RouteGuidance::new(
            &points,
            &[Crossing {
                first: 2,
                last: 3,
                center: Vec2::ZERO,
                entry: -Vec2::X,
                exit: Vec2::Y,
                roundabout_exit: None,
            }],
        );
        assert_eq!(guide.distances_m, [0.0, 1.0, 2.0, 3.0]);
        assert_eq!(guide.turns[0].distance_m, 2.0);
        assert_eq!(guide.turns[0].kind, TurnKind::Left);
    }
}
