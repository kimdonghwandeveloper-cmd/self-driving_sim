//! 자율 주행 모드. 경로 안내선을 따라 조향하고 속도를 정해 차량 입력을 만든다.
//!
//! 실제 자율주행 소프트웨어가 아니라, 안전관리자가 "지켜보다가 넘겨받는" 훈련을 하도록 만든 운전자 흉내다.
//! 값(순항 속도, 감속도, 정차 시간)은 교육용 임시값이며, 같은 상태에서는 항상 같은 입력을 낸다(결정적).

use glam::Vec2;

use super::road_geom::{point_at_distance, right_of};
use crate::vehicle::{DynamicsParams, Gear, Motion, VEHICLE_FOOTPRINT, VehicleInput};

/// 안내선을 다시 나누는 간격(m).
const STEP_M: f32 = 1.0;
/// 순항 속도(m/s, 15 km/h).
pub const CRUISE_MPS: f32 = 15.0 / 3.6;
/// 곡선에서 허용하는 횡가속도(m/s²).
const LATERAL_ACCEL_MPS2: f32 = 1.0;
/// 곡선·정류장·도착 앞에서 쓰는 감속도(m/s²).
const DECEL_MPS2: f32 = 1.0;
/// 보행자 앞에서 쓰는 감속도(m/s²).
const HAZARD_DECEL_MPS2: f32 = 2.0;
/// 조향 목표점까지 최소 거리(m)와 속도 비례 계수(s).
const LOOKAHEAD_MIN_M: f32 = 4.0;
const LOOKAHEAD_GAIN_S: f32 = 0.8;
/// 켤 수 있는 안내선과의 최대 거리(m)와 방향 차이(rad).
const ENGAGE_OFFSET_M: f32 = 1.5;
const ENGAGE_HEADING_RAD: f32 = 0.5;
/// 이보다 안내선에서 멀어지면 스스로 해제한다(m).
const OFF_ROUTE_M: f32 = 3.0;
/// 정류장 앞뒤로 차로 오른쪽으로 옮겨 가는 거리(m)와 정차 뒤 유지 거리(m).
const STOP_RAMP_M: f32 = 20.0;
const STOP_HOLD_M: f32 = 6.0;
/// 정류장으로 인정하는 안내선과의 최대 거리(m).
const STOP_MAX_OFFSET_M: f32 = 4.0;
/// 정류장 정차 시간(틱, 3초). 승하차 인정(2초)보다 길게 둔다.
pub const DWELL_TICKS: u32 = 192;
/// 정류장·도착 지점 정차 허용 오차(m)와 정지로 보는 속도(m/s).
const STOP_TOLERANCE_M: f32 = 0.6;
const STILL_MPS: f32 = 0.05;
/// 보행자를 살피는 앞쪽 거리(m), 차체 옆 여유를 더한 통로 반폭(m), 보행자 앞 정지 간격(m).
const HAZARD_LOOK_M: f32 = 30.0;
const CORRIDOR_HALF_M: f32 = 1.9;
const HAZARD_GAP_M: f32 = 2.5;
/// 보행자 걸음 예측 속도(m/s)와 최대 예측 시간(s).
const PERSON_MPS: f32 = 1.4;
const PREDICT_MAX_S: f32 = 4.0;
/// 속도 제어 비례 이득.
const SPEED_GAIN: f32 = 1.5;

/// 지금 자율 주행이 하고 있는 일. 화면 표시용이다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// 꺼짐(수동 운전).
    Off,
    /// 순항.
    Cruising,
    /// 곡선 앞 감속.
    Curve,
    /// 보행자 앞 양보·정지.
    Yielding,
    /// 정류장 접근.
    Approaching,
    /// 정류장 정차 중(남은 틱).
    Dwelling(u32),
    /// 경로 끝 도착·정지.
    Arrived,
}

impl Status {
    /// Godot에 넘기는 상태 이름.
    pub fn name(self) -> &'static str {
        match self {
            Status::Off => "off",
            Status::Cruising => "cruising",
            Status::Curve => "curve",
            Status::Yielding => "yielding",
            Status::Approaching => "approaching",
            Status::Dwelling(_) => "dwelling",
            Status::Arrived => "arrived",
        }
    }
}

/// 켜기를 거부한 사유.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    EngineOff,
    NotDrive,
    Emergency,
    OffRoute,
    Arrived,
}

impl Refusal {
    /// Godot에 넘기는 사유 이름.
    pub fn name(self) -> &'static str {
        match self {
            Refusal::EngineOff => "engine_off",
            Refusal::NotDrive => "not_drive",
            Refusal::Emergency => "emergency",
            Refusal::OffRoute => "off_route",
            Refusal::Arrived => "arrived",
        }
    }
}

/// 켜기 조건을 확인할 차량 상태.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Readiness {
    pub engine_on: bool,
    pub gear: Gear,
    pub emergency: bool,
}

/// 보행자 하나의 위치와 걷는 방향.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Walker {
    pub center: Vec2,
    pub heading_rad: f32,
}

/// 경로를 따라 달리는 자율 주행기.
#[derive(Debug, Clone)]
pub struct Autopilot {
    /// 1 m 간격으로 나눈 주행선(정류장 앞에서는 오른쪽으로 옮긴 선).
    path: Vec<Vec2>,
    /// `path` 점까지의 누적 거리(m).
    along: Vec<f32>,
    /// 중간 정류장 정차 지점의 누적 거리(m, 오름차순).
    stops: Vec<f32>,
    next_stop: usize,
    dwell: u32,
    /// 마지막으로 찾은 구간 번호(되돌아가지 않게 앞쪽 창만 찾는다).
    segment: usize,
    status: Status,
}

impl Autopilot {
    /// 안내선과 중간 정류장 정차 지점(후륜축 위치)으로 만든다. 안내선이 2 m보다 짧으면 `None`.
    ///
    /// 안내선에서 `STOP_MAX_OFFSET_M`보다 먼 정류장과 출발·도착 5 m 안의 정류장은 버린다.
    pub fn new(guide: &[Vec2], stop_points: &[Vec2]) -> Option<Self> {
        let total: f32 = guide.windows(2).map(|p| p[0].distance(p[1])).sum();
        if total < 2.0 {
            return None;
        }
        let count = (total / STEP_M).ceil() as usize;
        let mut base = Vec::with_capacity(count + 1);
        let mut normals = Vec::with_capacity(count + 1);
        for i in 0..=count {
            let d = (i as f32 * STEP_M).min(total - 1e-3);
            let (point, direction) = point_at_distance(guide, d)?;
            base.push(point);
            normals.push(right_of(direction));
        }
        // 정류장: 가장 가까운 점 번호와 오른쪽(+) 옆 거리.
        let mut stops: Vec<(usize, f32)> = stop_points
            .iter()
            .filter_map(|stop| {
                let (index, point) = base
                    .iter()
                    .enumerate()
                    .min_by(|a, b| a.1.distance(*stop).total_cmp(&b.1.distance(*stop)))?;
                let lateral = (*stop - *point).dot(normals[index]);
                let far = point.distance(*stop) > STOP_MAX_OFFSET_M;
                let edge = (index as f32) < 5.0 / STEP_M || index + (5.0 / STEP_M) as usize > count;
                (!far && !edge).then_some((index, lateral))
            })
            .collect();
        stops.sort_by_key(|s| s.0);
        let offset_at = |i: usize| -> f32 {
            let d = i as f32 * STEP_M;
            stops
                .iter()
                .map(|&(index, lateral)| {
                    let s = index as f32 * STEP_M;
                    let weight = if d <= s {
                        smooth(1.0 - (s - d) / STOP_RAMP_M)
                    } else if d <= s + STOP_HOLD_M {
                        1.0
                    } else {
                        smooth(1.0 - (d - s - STOP_HOLD_M) / STOP_RAMP_M)
                    };
                    lateral * weight
                })
                .max_by(|a, b| a.abs().total_cmp(&b.abs()))
                .unwrap_or(0.0)
        };
        let path: Vec<Vec2> = (0..base.len())
            .map(|i| base[i] + normals[i] * offset_at(i))
            .collect();
        let along: Vec<f32> = std::iter::once(0.0)
            .chain(path.windows(2).scan(0.0, |acc, p| {
                *acc += p[0].distance(p[1]);
                Some(*acc)
            }))
            .collect();
        let stops = stops.iter().map(|&(index, _)| along[index]).collect();
        Some(Self {
            path,
            along,
            stops,
            next_stop: 0,
            dwell: 0,
            segment: 0,
            status: Status::Off,
        })
    }

    /// 켜져 있는지.
    pub fn engaged(&self) -> bool {
        self.status != Status::Off
    }

    /// 지금 상태.
    pub fn status(&self) -> Status {
        self.status
    }

    /// 주행선 전체 길이(m).
    pub fn length_m(&self) -> f32 {
        *self.along.last().expect("at least two points")
    }

    /// 중간 정류장 수.
    pub fn stop_count(&self) -> usize {
        self.stops.len()
    }

    /// 이번 운행에서 정차를 마친 중간 정류장 수.
    pub fn stops_served(&self) -> usize {
        self.next_stop
    }

    /// 주행선 점 목록(화면 표시·시험용).
    pub fn path(&self) -> &[Vec2] {
        &self.path
    }

    /// 시작 위치 복귀: 끄고 정류장 진행을 처음으로 돌린다.
    pub fn reset(&mut self) {
        self.status = Status::Off;
        self.next_stop = 0;
        self.dwell = 0;
        self.segment = 0;
    }

    /// 끈다(운전자 개입·해제). 정류장 진행은 유지한다.
    pub fn disengage(&mut self) {
        self.status = Status::Off;
        self.dwell = 0;
    }

    /// 조건을 확인하고 켠다. 시동 켜짐, 기어 D, 비상 정지 해제, 안내선 1.5 m·약 30° 안이어야 한다.
    pub fn engage(&mut self, motion: &Motion, ready: Readiness) -> Result<(), Refusal> {
        if !ready.engine_on {
            return Err(Refusal::EngineOff);
        }
        if ready.emergency {
            return Err(Refusal::Emergency);
        }
        if ready.gear != Gear::Drive {
            return Err(Refusal::NotDrive);
        }
        let axle = Vec2::new(motion.x_m, motion.z_m);
        let (segment, along, offset) = self.nearest(axle, 0, self.path.len() - 1);
        let direction = (self.path[segment + 1] - self.path[segment]).normalize_or_zero();
        let (fx, fz) = motion.forward();
        let angle = Vec2::new(fx, fz).angle_to(direction).abs();
        if offset > ENGAGE_OFFSET_M || angle > ENGAGE_HEADING_RAD {
            return Err(Refusal::OffRoute);
        }
        if self.length_m() - along < STOP_TOLERANCE_M + 1.0 {
            return Err(Refusal::Arrived);
        }
        self.segment = segment;
        // 이미 지난 정류장은 건너뛴다.
        while self
            .stops
            .get(self.next_stop)
            .is_some_and(|&s| s < along - STOP_TOLERANCE_M)
        {
            self.next_stop += 1;
        }
        self.dwell = 0;
        self.status = Status::Cruising;
        Ok(())
    }

    /// 한 틱의 입력을 만든다. 안내선에서 `OFF_ROUTE_M`보다 멀어지면 끄고 `None`을 돌려준다.
    ///
    /// `speed_mps`는 틱 시작 속도, `walkers`는 지금 보행자 위치다. 꺼져 있으면 `None`.
    pub fn drive(
        &mut self,
        motion: &Motion,
        speed_mps: f32,
        params: &DynamicsParams,
        walkers: &[Walker],
    ) -> Option<VehicleInput> {
        if !self.engaged() {
            return None;
        }
        let axle = Vec2::new(motion.x_m, motion.z_m);
        let window = (self.segment + 200).min(self.path.len() - 1);
        let (segment, along, offset) = self.nearest(axle, self.segment, window);
        if offset > OFF_ROUTE_M {
            self.disengage();
            return None;
        }
        self.segment = segment;
        let (fx, fz) = motion.forward();
        let forward = Vec2::new(fx, fz);
        let steering = self.steer(axle, forward, along, speed_mps, params);

        // 정류장 정차와 도착 정지는 제동을 유지한다.
        let end = self.length_m();
        if let Status::Dwelling(_) = self.status {
            self.dwell += 1;
            if self.dwell >= DWELL_TICKS {
                self.next_stop += 1;
                self.dwell = 0;
                self.status = Status::Cruising;
            } else {
                self.status = Status::Dwelling(DWELL_TICKS - self.dwell);
                return Some(hold(steering));
            }
        }
        if self.status == Status::Arrived {
            return Some(hold(steering));
        }
        if let Some(&stop) = self.stops.get(self.next_stop) {
            if along > stop + STOP_TOLERANCE_M * 3.0 {
                // 지나쳐 버린 정류장은 포기한다.
                self.next_stop += 1;
            } else if (stop - along).abs() <= STOP_TOLERANCE_M && speed_mps.abs() < STILL_MPS {
                self.dwell = 0;
                self.status = Status::Dwelling(DWELL_TICKS);
                return Some(hold(steering));
            }
        }
        if end - along <= STOP_TOLERANCE_M && speed_mps.abs() < STILL_MPS {
            self.status = Status::Arrived;
            return Some(hold(steering));
        }

        let mut target = CRUISE_MPS;
        let mut status = Status::Cruising;
        let curve = self.curve_limit(along);
        if curve < target {
            (target, status) = (curve, Status::Curve);
        }
        let stop_point = self
            .stops
            .get(self.next_stop)
            .copied()
            .unwrap_or(end)
            .min(end);
        let approach = stop_limit(stop_point - along, DECEL_MPS2);
        if approach < target {
            (target, status) = (approach, Status::Approaching);
        }
        if let Some(gap) = self.hazard_gap(axle, along, speed_mps, walkers) {
            let yielding = stop_limit(gap, HAZARD_DECEL_MPS2);
            if yielding < target {
                (target, status) = (yielding, Status::Yielding);
            }
        }
        self.status = status;
        let error = target - speed_mps;
        let mut input = VehicleInput {
            throttle: (error * SPEED_GAIN).clamp(0.0, 1.0),
            brake: (-error * SPEED_GAIN).clamp(0.0, 1.0),
            steering,
        };
        if target < STILL_MPS && speed_mps.abs() < 0.3 {
            input = hold(steering);
        }
        Some(input)
    }

    /// `from..to` 구간 중 `point`에 가장 가까운 구간 번호, 그 위 누적 거리, 옆 거리를 찾는다.
    fn nearest(&self, point: Vec2, from: usize, to: usize) -> (usize, f32, f32) {
        let last = self.path.len() - 2;
        (from.min(last)..to.clamp(from.min(last) + 1, last + 1))
            .map(|k| {
                let (a, b) = (self.path[k], self.path[k + 1]);
                let length = a.distance(b).max(1e-6);
                let t = ((point - a).dot(b - a) / (length * length)).clamp(0.0, 1.0);
                (k, self.along[k] + t * length, point.distance(a.lerp(b, t)))
            })
            .min_by(|x, y| x.2.total_cmp(&y.2))
            .expect("non-empty window")
    }

    /// 누적 거리 `d`의 주행선 점(끝을 넘으면 끝점).
    fn point_at(&self, d: f32) -> Vec2 {
        let d = d.clamp(0.0, self.length_m());
        let i = self
            .along
            .partition_point(|&a| a <= d)
            .clamp(1, self.path.len() - 1);
        let (a, b) = (self.path[i - 1], self.path[i]);
        let span = (self.along[i] - self.along[i - 1]).max(1e-6);
        a.lerp(b, (d - self.along[i - 1]) / span)
    }

    /// 순수 추종(pure pursuit)으로 조향 입력(-1..1)을 구한다.
    fn steer(
        &self,
        axle: Vec2,
        forward: Vec2,
        along: f32,
        speed: f32,
        params: &DynamicsParams,
    ) -> f32 {
        let lookahead = (LOOKAHEAD_GAIN_S * speed.abs()).max(LOOKAHEAD_MIN_M);
        let target = self.point_at(along + lookahead);
        let relative = target - axle;
        let alpha = relative.dot(right_of(forward)).atan2(relative.dot(forward));
        let angle = (2.0 * params.wheelbase_m * alpha.sin() / lookahead).atan();
        (angle / params.max_steer_angle_deg.to_radians()).clamp(-1.0, 1.0)
    }

    /// 앞쪽 곡선의 곡률로 지금 낼 수 있는 최고 속도(m/s)를 구한다.
    fn curve_limit(&self, along: f32) -> f32 {
        let reach = CRUISE_MPS * CRUISE_MPS / (2.0 * DECEL_MPS2) + LOOKAHEAD_MIN_M;
        let start = self.along.partition_point(|&a| a < along).max(2);
        let mut limit = f32::INFINITY;
        for i in start..self.path.len().saturating_sub(2) {
            let ahead = self.along[i] - along;
            if ahead > reach {
                break;
            }
            let before = self.path[i] - self.path[i - 2];
            let after = self.path[i + 2] - self.path[i];
            let turn = before.angle_to(after).abs();
            let span = (before.length() + after.length()) * 0.5;
            if turn < 1e-3 || span < 1e-3 {
                continue;
            }
            let fastest = (LATERAL_ACCEL_MPS2 * span / turn).sqrt();
            limit = limit.min((fastest * fastest + 2.0 * DECEL_MPS2 * ahead.max(0.0)).sqrt());
        }
        limit
    }

    /// 통로 안에 있거나 곧 들어올 보행자 앞에서 멈출 수 있는 남은 거리(m)를 구한다.
    fn hazard_gap(&self, axle: Vec2, along: f32, speed: f32, walkers: &[Walker]) -> Option<f32> {
        let front = VEHICLE_FOOTPRINT.rear_axle_to_center_m + VEHICLE_FOOTPRINT.length_m * 0.5;
        let from = self.segment;
        let to = (from + ((HAZARD_LOOK_M + front) / STEP_M) as usize + 2).min(self.path.len() - 1);
        walkers
            .iter()
            .filter(|w| w.center.distance(axle) < HAZARD_LOOK_M + front + CORRIDOR_HALF_M * 2.0)
            .filter_map(|walker| {
                let (k, at, lateral) = self.nearest(walker.center, from, to);
                let ahead = at - along;
                if ahead < 0.0 {
                    return None;
                }
                let normal = right_of((self.path[k + 1] - self.path[k]).normalize_or_zero());
                let now = (walker.center - self.path[k]).dot(normal);
                let step = Vec2::new(-walker.heading_rad.sin(), -walker.heading_rad.cos());
                let seconds = (ahead / speed.abs().max(1.0)).min(PREDICT_MAX_S);
                let later = now + step.dot(normal) * PERSON_MPS * seconds;
                let inside = lateral < CORRIDOR_HALF_M
                    || later.abs() < CORRIDOR_HALF_M
                    || now.signum() != later.signum();
                inside.then_some(ahead - front - HAZARD_GAP_M)
            })
            .min_by(f32::total_cmp)
    }
}

/// 0..1 값을 부드러운 계단(3t² - 2t³)으로 바꾼다. 범위 밖은 자른다.
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// 남은 거리 `gap`(m)에서 감속도 `decel`로 멈출 수 있는 최고 속도.
fn stop_limit(gap: f32, decel: f32) -> f32 {
    (2.0 * decel * gap.max(0.0)).sqrt()
}

/// 최대 제동으로 세워 둔다.
fn hold(steering: f32) -> VehicleInput {
    VehicleInput {
        throttle: 0.0,
        brake: 1.0,
        steering,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::VehicleConfig;
    use crate::session::{DeviceTick, DriveSession};
    use crate::vehicle::VehicleCommand;
    use std::path::Path;

    /// 여수 셔틀 코스와 중간 정류장 두 곳(노란 칸 중심, 안내선 오른쪽 1.5 m)을 읽는다.
    fn shuttle() -> (crate::world::CourseDef, Vec<Vec2>) {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/maps/yeosu/shuttle.toml");
        let course = crate::world::map::load_map_course(&path).unwrap();
        let stops = [
            (Vec2::new(-119.0, 520.8), Vec2::new(119.2, 123.9)),
            (Vec2::new(324.0, 833.3), Vec2::new(90.0, 12.4)),
        ]
        .map(|(point, direction)| point + right_of(direction.normalize()) * 1.5)
        .to_vec();
        (course, stops)
    }

    /// 시동·D로 준비한 세션.
    fn ready_session(course: crate::world::CourseDef) -> DriveSession {
        let mut session = DriveSession::new(course, &VehicleConfig::default());
        session
            .apply_before_start(VehicleCommand::ToggleEngine)
            .unwrap();
        session
            .apply_before_start(VehicleCommand::RequestGear(Gear::Drive))
            .unwrap();
        session
    }

    /// 세션 상태로 켜기 조건을 만든다.
    fn readiness(session: &DriveSession) -> Readiness {
        Readiness {
            engine_on: session.engine_on(),
            gear: session.state().gear(),
            emergency: session.emergency_active(),
        }
    }

    /// 여수 셔틀 노선을 처음부터 끝까지 스스로 달리며 시설물에 닿지 않고, 두 정류장에서 서고, 끝에서 멈추는지 확인한다.
    #[test]
    fn drives_yeosu_shuttle_route_with_stops() {
        let (course, stops) = shuttle();
        let guide = course.route_guidance.points.clone();
        let mut pilot = Autopilot::new(&guide, &stops).unwrap();
        assert_eq!(pilot.stop_count(), 2);
        let mut session = ready_session(course);
        let params = DynamicsParams::default();
        pilot.engage(session.motion(), readiness(&session)).unwrap();
        let (mut impacts, mut dwell_ticks, mut max_speed) = (0, 0, 0.0f32);
        for _ in 0..64 * 900 {
            let speed = session.state().speed_mps();
            max_speed = max_speed.max(speed);
            let input = pilot.drive(session.motion(), speed, &params, &[]);
            assert!(input.is_some(), "disengaged at {:?}", session.motion());
            if matches!(pilot.status(), Status::Dwelling(_)) {
                dwell_ticks += 1;
            }
            let report = session.tick(&DeviceTick {
                input,
                ..DeviceTick::default()
            });
            impacts += usize::from(report.collided.is_some());
            if pilot.status() == Status::Arrived {
                break;
            }
        }
        assert_eq!(pilot.status(), Status::Arrived);
        assert_eq!(impacts, 0);
        assert_eq!(pilot.stops_served(), 2);
        assert!(dwell_ticks >= 2 * DWELL_TICKS as usize - 2, "{dwell_ticks}");
        assert!(max_speed <= CRUISE_MPS + 0.2, "{max_speed}");
        let end = *guide.last().unwrap();
        let at = Vec2::new(session.motion().x_m, session.motion().z_m);
        assert!(at.distance(end) < 2.0, "{at}");
    }

    /// 앞을 가로지르는 보행자 앞에서 멈추고, 보행자가 비키면 다시 출발한다.
    #[test]
    fn yields_to_walker_ahead_then_continues() {
        let guide = [Vec2::ZERO, Vec2::new(0.0, -200.0)];
        let mut pilot = Autopilot::new(&guide, &[]).unwrap();
        let motion = Motion::default();
        let ready = Readiness {
            engine_on: true,
            gear: Gear::Drive,
            emergency: false,
        };
        pilot.engage(&motion, ready).unwrap();
        let params = DynamicsParams::default();
        // 8 m 앞 길 한가운데 서 있는 사람. 순항 속도에서 정지 간격을 지키려면 바로 감속해야 한다.
        let walker = Walker {
            center: Vec2::new(0.0, -8.0),
            heading_rad: std::f32::consts::FRAC_PI_2,
        };
        let input = pilot
            .drive(&motion, CRUISE_MPS, &params, &[walker])
            .unwrap();
        assert_eq!(pilot.status(), Status::Yielding);
        assert!(input.brake > 0.5 && input.throttle == 0.0, "{input:?}");
        // 바로 앞(정지 간격 안)이면 정지 상태로 제동을 유지한다.
        let close = Walker {
            center: Vec2::new(0.0, -5.0),
            ..walker
        };
        let input = pilot.drive(&motion, 0.0, &params, &[close]).unwrap();
        assert_eq!(input.brake, 1.0);
        // 길 밖으로 멀어지는 사람은 무시한다.
        let away = Walker {
            center: Vec2::new(6.0, -12.0),
            heading_rad: -std::f32::consts::FRAC_PI_2,
        };
        let input = pilot.drive(&motion, 0.0, &params, &[away]).unwrap();
        assert_eq!(pilot.status(), Status::Cruising);
        assert!(input.throttle > 0.5, "{input:?}");
    }

    /// 켜기 조건을 확인하고, 안내선에서 크게 벗어나면 스스로 꺼진다.
    #[test]
    fn engage_checks_and_off_route_release() {
        let guide = [Vec2::ZERO, Vec2::new(0.0, -100.0)];
        let mut pilot = Autopilot::new(&guide, &[]).unwrap();
        let motion = Motion::default();
        let ready = Readiness {
            engine_on: true,
            gear: Gear::Drive,
            emergency: false,
        };
        let refuse = |pilot: &mut Autopilot, motion: &Motion, ready| {
            pilot.engage(motion, ready).unwrap_err()
        };
        assert_eq!(
            refuse(
                &mut pilot,
                &motion,
                Readiness {
                    engine_on: false,
                    ..ready
                }
            ),
            Refusal::EngineOff
        );
        assert_eq!(
            refuse(
                &mut pilot,
                &motion,
                Readiness {
                    gear: Gear::Park,
                    ..ready
                }
            ),
            Refusal::NotDrive
        );
        assert_eq!(
            refuse(
                &mut pilot,
                &motion,
                Readiness {
                    emergency: true,
                    ..ready
                }
            ),
            Refusal::Emergency
        );
        let aside = Motion { x_m: 2.0, ..motion };
        assert_eq!(refuse(&mut pilot, &aside, ready), Refusal::OffRoute);
        let backwards = Motion {
            heading_rad: std::f32::consts::PI,
            ..motion
        };
        assert_eq!(refuse(&mut pilot, &backwards, ready), Refusal::OffRoute);
        assert!(!pilot.engaged());
        pilot.engage(&motion, ready).unwrap();
        let params = DynamicsParams::default();
        let far = Motion { x_m: 4.0, ..motion };
        assert!(pilot.drive(&far, 3.0, &params, &[]).is_none());
        assert!(!pilot.engaged());
    }
}
