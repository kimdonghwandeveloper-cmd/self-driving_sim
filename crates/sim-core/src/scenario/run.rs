//! 시나리오 한 번의 실행 상태(Phase 5-1): 시작 전 안내 → 진행 ⇄ 일시정지 → 끝(성공·실패·중단).
//!
//! [`ScenarioRun`]은 주행 세션([`DriveSession`])을 진행 중에만 한 틱씩 돌리고, 틱마다 현재 단계의 완료 조건·
//! 이벤트 조건·실패 조건을 판정한다. 시간은 진행 중 틱 수 × [`DT`]라서 일시정지·화면 프레임과 무관하게 재현된다.
//!
//! 5-2~5-5: 진행 중 틱마다 기어 오류·과도한 입력·충돌·비상 정지·정지 위치·위험 등장·제동 반응을 기록하고
//! ([`RecordEvent`]), 재현용 입력 열([`TrackEntry`])을 남긴다. 보행자 대체 객체는 등장 틱부터 정해진 경로를
//! 일정 속도로 지나가며, 차체와 겹치면 충돌로 센다(차량을 막지는 않는다).

use std::time::SystemTime;

use glam::Vec2;

use super::record::{RecordEvent, RecordKind, TrackEntry, push_track};
use super::{Action, Condition, ScenarioDef, ScenarioError, StepDef};
use crate::config::VehicleConfig;
use crate::session::{DT, DeviceTick, DriveSession, TickReport};
use crate::vehicle::collision::{GroundRect, VEHICLE_FOOTPRINT};
use crate::vehicle::dynamics::Motion;
use crate::vehicle::state::{EngineState, Gear, VehicleCommand, VehicleInput};
use crate::world::CourseDef;
use crate::world::course::{Collider, ColliderKind};

/// 시나리오가 끝난 방식.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// 모든 단계를 끝냄.
    Success,
    /// 시간 제한을 넘김.
    TimeLimit,
    /// 허용 충돌 횟수를 넘김.
    Collisions,
    /// 사용자가 끝냄.
    Aborted,
}

impl Outcome {
    /// 계약 이름(`"success"` 등)을 반환한다.
    pub fn name(self) -> &'static str {
        match self {
            Outcome::Success => "success",
            Outcome::TimeLimit => "time_limit",
            Outcome::Collisions => "collisions",
            Outcome::Aborted => "aborted",
        }
    }
}

/// 실행 단계. 주행 세션은 [`Phase::Running`]에서만 틱이 돈다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// 시작 전 안내. 차량은 시작 조건 그대로 멈춰 있다.
    Briefing,
    /// 진행 중.
    Running,
    /// 일시정지. 차량·시간이 멈춘다.
    Paused,
    /// 끝남. 차량은 끝난 순간 그대로 멈춘다.
    Finished(Outcome),
}

impl Phase {
    /// 계약 이름(`"briefing"`, `"running"`, `"paused"`, `"finished"`)을 반환한다.
    pub fn name(self) -> &'static str {
        match self {
            Phase::Briefing => "briefing",
            Phase::Running => "running",
            Phase::Paused => "paused",
            Phase::Finished(_) => "finished",
        }
    }
}

/// 사용자 조작(시작·일시정지·계속·재시작·종료).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// 시작 전 안내 → 진행.
    Start,
    /// 진행 → 일시정지.
    Pause,
    /// 일시정지 → 진행.
    Resume,
    /// 어느 단계에서든 시작 조건으로 되돌리고 시작 전 안내로.
    Restart,
    /// 끝나지 않았으면 중단으로 끝낸다.
    End,
}

impl Control {
    /// 계약 이름(`"start"` 등)을 조작으로 바꾼다. 모르는 이름이면 `None`.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "start" => Some(Control::Start),
            "pause" => Some(Control::Pause),
            "resume" => Some(Control::Resume),
            "restart" => Some(Control::Restart),
            "end" => Some(Control::End),
            _ => None,
        }
    }
}

/// 지금 단계에서 받을 수 없는 조작.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlRejected;

/// 틱 하나에서 시나리오에 일어난 일(처리 순서대로).
#[derive(Debug, Clone, PartialEq)]
pub enum ScenarioUpdate {
    /// 단계(번호)를 끝냄.
    StepDone(usize),
    /// 메시지 이벤트가 일어남.
    Message(String),
    /// 시나리오가 끝남.
    Finished(Outcome),
}

/// 보행자별 반응을 물리 틱으로 유지한다. 접촉은 새로 겹치는 틱에만 기록한다.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PedestrianReaction {
    previous_body: Option<GroundRect>,
    pub touching: bool,
    near_ticks: u16,
    hit_ticks: u16,
}

impl PedestrianReaction {
    /// 차체가 보행자 쪽으로 가까워진 경우만 근접으로 보고 실제 접촉을 우선한다.
    pub fn update(&mut self, body: GroundRect, person: GroundRect) -> bool {
        let previous = self.previous_body.replace(body);
        let depth = body.penetration(&person);
        let started = depth > 0.0 && !self.touching;
        self.touching = depth > 0.0;
        self.near_ticks = self.near_ticks.saturating_sub(1);
        self.hit_ticks = self.hit_ticks.saturating_sub(1);
        if self.touching {
            self.hit_ticks = 128;
            self.near_ticks = 0;
        } else if self.hit_ticks == 0
            && depth > -0.9
            && previous.is_some_and(|prev| depth - prev.penetration(&person) > 0.3 * DT)
        {
            self.near_ticks = 64;
        }
        started
    }

    /// 접촉 중과 접촉이 끝난 뒤 2초 동안 충돌 반응을 유지한다.
    pub fn hit(&self) -> bool {
        self.hit_ticks > 0
    }

    /// 표시용 경고 종류와 마지막 0.25초의 자세 복귀 비율을 반환한다.
    pub fn pose(&self) -> (&'static str, f32) {
        let kind = if self.hit() {
            "hit"
        } else if self.near_ticks > 0 {
            "near"
        } else {
            ""
        };
        (
            kind,
            (f32::from(self.hit_ticks.max(self.near_ticks)) / 16.0).min(1.0),
        )
    }
}

/// 등장한 보행자 대체 객체 하나의 상태.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ActiveHazard {
    /// `def.hazards` 번호.
    def: usize,
    /// 등장한 틱.
    spawn_tick: u64,
    reaction: PedestrianReaction,
    /// 제동 시작을 이미 기록했는지.
    reacted: bool,
}

/// 화면에 그릴 보행자 대체 객체 하나(지금 틱의 자세).
#[derive(Debug, Clone, PartialEq)]
pub struct HazardView {
    pub id: String,
    pub reaction: (&'static str, f32),
    /// 보행 애니메이션용 이동 거리. 끝점에서 정지하면 0.
    pub stride_m: f32,
    /// 중심 (x, z) m.
    pub center: Vec2,
    /// 진행 방향(rad, 0이면 -Z).
    pub heading_rad: f32,
    /// 바닥 크기(폭, 앞뒤) m.
    pub size_m: [f32; 2],
    pub height_m: f32,
}

/// 시나리오 한 번의 실행 상태.
#[derive(Debug, Clone)]
pub struct ScenarioRun {
    def: ScenarioDef,
    /// 시작 자세를 반영한 코스. 재시작 때 이 코스로 주행 세션을 새로 만든다.
    course: CourseDef,
    config: VehicleConfig,
    phase: Phase,
    /// 진행 중 처리한 틱 수.
    ticks: u64,
    /// 시작 뒤 움직인 거리(m, 속도 크기 적분).
    travel_m: f32,
    /// 시작 뒤 새로 시작된 충돌 횟수.
    collisions: u32,
    /// 시작 뒤 가장 큰 충돌 속도 변화(m/s, 2-7). 충돌이 없으면 0.
    max_impact_delta_v_mps: f32,
    /// 지금 단계 번호. 모든 단계를 끝내면 단계 수와 같다.
    step: usize,
    /// 끝낸 단계마다 끝낸 틱.
    step_done_ticks: Vec<u64>,
    /// 이벤트마다 이미 일어났는지.
    fired: Vec<bool>,
    /// 띄우고 있는 메시지와 사라질 틱.
    message: Option<(String, u64)>,
    /// 시작 뒤 후진한 거리(m).
    reversed_m: f32,
    /// 사건 기록(일어난 순서).
    records: Vec<RecordEvent>,
    /// 재현용 입력 열.
    track: Vec<TrackEntry>,
    /// 직전 진행 틱의 연속 입력(과도한 입력의 시작 판정).
    last_input: VehicleInput,
    /// 등장한 보행자 대체 객체(등장 순서).
    hazards: Vec<ActiveHazard>,
    /// 처음 시작한 시각과 끝난 시각(벽시계, 결과 파일용). 재시작하면 지운다.
    started_at: Option<SystemTime>,
    ended_at: Option<SystemTime>,
}

impl ScenarioRun {
    /// 검사를 마친 시나리오와 코스로 실행 상태와 시작 조건을 맞춘 주행 세션을 만든다(시작 전 안내 단계).
    /// 시나리오의 고정 장애물은 코스 충돌 경계에 더한다.
    /// 목표가 필요한 조건인데 코스에 목표가 없거나 시작 조건을 적용하지 못하면 오류다.
    pub fn new(
        def: ScenarioDef,
        mut course: CourseDef,
        config: &VehicleConfig,
    ) -> Result<(Self, DriveSession), ScenarioError> {
        if def.needs_goal() && course.goal.is_none() {
            return Err(ScenarioError(format!(
                "코스 \"{}\"에 목표가 없어 stop_at_goal 조건을 쓸 수 없습니다",
                def.course
            )));
        }
        if let Some([x_m, z_m]) = def.start.position_m {
            course.start = Motion {
                x_m,
                z_m,
                heading_rad: def.start.heading_deg.unwrap_or(0.0).to_radians(),
                ..Motion::default()
            };
        }
        course
            .colliders
            .extend(def.obstacles.iter().map(|obstacle| Collider {
                rect: GroundRect::axis_aligned(
                    Vec2::from(obstacle.position_m),
                    Vec2::from(obstacle.size_m),
                ),
                height_m: obstacle.height_m,
                kind: ColliderKind::Obstacle,
            }));
        let run = Self {
            fired: vec![false; def.events.len()],
            def,
            course,
            config: config.clone(),
            phase: Phase::Briefing,
            ticks: 0,
            travel_m: 0.0,
            collisions: 0,
            max_impact_delta_v_mps: 0.0,
            step: 0,
            step_done_ticks: Vec::new(),
            message: None,
            reversed_m: 0.0,
            records: Vec::new(),
            track: Vec::new(),
            last_input: VehicleInput::default(),
            hazards: Vec::new(),
            started_at: None,
            ended_at: None,
        };
        let drive = run.fresh_session()?;
        Ok((run, drive))
    }

    /// 시작 조건(시동·기어·자세)을 맞춘 새 주행 세션을 만든다.
    fn fresh_session(&self) -> Result<DriveSession, ScenarioError> {
        let mut drive = DriveSession::new(self.course.clone(), &self.config);
        let mut commands = Vec::new();
        if self.def.start.engine_on {
            commands.push(VehicleCommand::ToggleEngine);
        }
        let gear = self.def.start.gear.gear();
        if gear != Gear::Park {
            commands.push(VehicleCommand::RequestGear(gear));
        }
        for command in commands {
            drive.apply_before_start(command).map_err(|error| {
                ScenarioError(format!("시작 조건을 적용하지 못했습니다: {error}"))
            })?;
        }
        Ok(drive)
    }

    /// 시나리오 정의를 반환한다.
    pub fn def(&self) -> &ScenarioDef {
        &self.def
    }

    /// 실행 단계를 반환한다.
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// 진행 중이면 `true`(주행 세션이 틱을 도는 단계).
    pub fn is_running(&self) -> bool {
        self.phase == Phase::Running
    }

    /// 경과 시간(s, 일시정지 제외).
    pub fn elapsed_s(&self) -> f32 {
        self.ticks as f32 * DT
    }

    /// 시작 뒤 움직인 거리(m).
    pub fn travel_m(&self) -> f32 {
        self.travel_m
    }

    /// 시작 뒤 충돌 횟수.
    pub fn collisions(&self) -> u32 {
        self.collisions
    }

    /// 시작 뒤 가장 큰 충돌 속도 변화(m/s, 2-7). 충돌이 없으면 0. 크기는 시뮬레이터 임시값으로 계산한 값이다.
    pub fn max_impact_delta_v_mps(&self) -> f32 {
        self.max_impact_delta_v_mps
    }

    /// 끝낸 단계 수.
    pub fn steps_done(&self) -> usize {
        self.step
    }

    /// 끝낸 단계마다 끝낸 시각(s, 경과 시간 기준).
    pub fn step_done_times_s(&self) -> Vec<f32> {
        self.step_done_ticks
            .iter()
            .map(|tick| *tick as f32 * DT)
            .collect()
    }

    /// 지금 해야 할 단계. 모든 단계를 끝냈으면 `None`.
    pub fn current_step(&self) -> Option<&StepDef> {
        self.def.steps.get(self.step)
    }

    /// 지금 띄우고 있는 메시지.
    pub fn message(&self) -> Option<&str> {
        self.message
            .as_ref()
            .filter(|(_, until)| self.ticks < *until)
            .map(|(text, _)| text.as_str())
    }

    /// 진행 중 처리한 틱 수.
    pub fn ticks(&self) -> u64 {
        self.ticks
    }

    /// 시작 뒤 후진한 거리(m).
    pub fn reversed_m(&self) -> f32 {
        self.reversed_m
    }

    /// 시나리오 코스(시작 자세·시나리오 장애물 반영).
    pub fn course(&self) -> &CourseDef {
        &self.course
    }

    /// 사건 기록(일어난 순서).
    pub fn records(&self) -> &[RecordEvent] {
        &self.records
    }

    /// 재현용 입력 열.
    pub fn track(&self) -> &[TrackEntry] {
        &self.track
    }

    /// 처음 시작한 시각(벽시계). 시작 전이면 `None`.
    pub fn started_at(&self) -> Option<SystemTime> {
        self.started_at
    }

    /// 끝난 시각(벽시계). 끝나기 전이면 `None`.
    pub fn ended_at(&self) -> Option<SystemTime> {
        self.ended_at
    }

    /// 지금 보이는 보행자 대체 객체(등장했고 아직 사라지지 않은 것).
    pub fn visible_hazards(&self) -> Vec<HazardView> {
        self.hazards
            .iter()
            .filter_map(|active| {
                let def = &self.def.hazards[active.def];
                let walked = self.walked_m(active);
                let (center, heading_rad) = def.pose_at(walked)?;
                Some(HazardView {
                    id: def.id.clone(),
                    reaction: active.reaction.pose(),
                    stride_m: if center == Vec2::from(*def.path_m.last()?) {
                        0.0
                    } else {
                        walked
                    },
                    center,
                    heading_rad,
                    size_m: def.size_m,
                    height_m: def.height_m,
                })
            })
            .collect()
    }

    /// 등장 뒤 걸은 거리(m).
    fn walked_m(&self, active: &ActiveHazard) -> f32 {
        self.def.hazards[active.def].speed_mps * (self.ticks - active.spawn_tick) as f32 * DT
    }

    /// 사건 하나를 지금 틱으로 기록한다.
    fn record(&mut self, kind: RecordKind) {
        self.records.push(RecordEvent::new(self.ticks, kind));
    }

    /// 끝난 상태로 바꾸고 끝 사건·시각을 남긴다.
    fn finish(&mut self, outcome: Outcome) {
        self.phase = Phase::Finished(outcome);
        self.ended_at = Some(SystemTime::now());
        self.record(RecordKind::Finished {
            outcome: outcome.name().to_owned(),
        });
    }

    /// 사용자 조작을 바로 적용한다. 재시작은 `drive`를 시작 조건의 새 세션으로 바꾼다.
    /// 지금 단계에서 받을 수 없는 조작이면 아무것도 바꾸지 않는다.
    pub fn control(
        &mut self,
        control: Control,
        drive: &mut DriveSession,
    ) -> Result<(), ControlRejected> {
        self.phase = match (control, self.phase) {
            (Control::Start, Phase::Briefing) => {
                self.started_at = Some(SystemTime::now());
                Phase::Running
            }
            (Control::Resume, Phase::Paused) => Phase::Running,
            (Control::Pause, Phase::Running) => Phase::Paused,
            (Control::End, Phase::Briefing | Phase::Running | Phase::Paused) => {
                self.finish(Outcome::Aborted);
                return Ok(());
            }
            (Control::Restart, _) => {
                // 시작 조건은 생성 때 한 번 적용해 봤으므로 다시 실패하지 않는다.
                *drive = self.fresh_session().map_err(|_| ControlRejected)?;
                self.ticks = 0;
                self.travel_m = 0.0;
                self.reversed_m = 0.0;
                self.collisions = 0;
                self.max_impact_delta_v_mps = 0.0;
                self.step = 0;
                self.step_done_ticks.clear();
                self.fired.fill(false);
                self.message = None;
                self.records.clear();
                self.track.clear();
                self.last_input = VehicleInput::default();
                self.hazards.clear();
                self.started_at = None;
                self.ended_at = None;
                Phase::Briefing
            }
            _ => return Err(ControlRejected),
        };
        Ok(())
    }

    /// 진행 중이면 주행 세션을 한 틱 돌리고 단계·이벤트·끝 조건을 판정한다. 진행 중이 아니면 `None`(세션은 그대로).
    ///
    /// 판정 순서: 입력 열·거리 누적 → 사건 기록(기어 오류·과도한 입력·비상 정지·충돌·복귀) → 단계 완료
    /// (같은 틱에 여러 단계 가능) → 이벤트 → 보행자 대체 객체 접촉·제동 반응 → 충돌 초과 실패 → 성공 → 시간 초과 실패.
    pub fn tick(
        &mut self,
        drive: &mut DriveSession,
        device: &DeviceTick,
    ) -> Option<(TickReport, Vec<ScenarioUpdate>)> {
        if !self.is_running() {
            return None;
        }
        let speed_before = drive.state().speed_mps();
        let report = drive.tick(device);
        let mut updates = Vec::new();
        self.ticks += 1;
        let input = drive.state().input();
        push_track(&mut self.track, input, &report.results);
        let speed = drive.state().speed_mps();
        self.travel_m += speed.abs() * DT;
        if speed < 0.0 {
            self.reversed_m += -speed * DT;
        }
        self.record_tick(&report, drive, input, speed_before);
        while let Some(step) = self.def.steps.get(self.step) {
            if !self.holds(&step.done, drive) {
                break;
            }
            let (id, stop_error) = (step.id.clone(), self.stop_error(&step.done, drive));
            self.step_done_ticks.push(self.ticks);
            updates.push(ScenarioUpdate::StepDone(self.step));
            self.step += 1;
            self.record(RecordKind::StepDone { step: id.clone() });
            if let Some((error_m, center)) = stop_error {
                self.record(RecordKind::StopPosition {
                    step: id,
                    error_m,
                    x_m: center.x,
                    z_m: center.y,
                });
            }
        }
        for index in 0..self.def.events.len() {
            if self.fired[index] || !self.holds(&self.def.events[index].when, drive) {
                continue;
            }
            self.fired[index] = true;
            match self.def.events[index].action.clone() {
                Action::Message { text, duration_s } => {
                    let duration_ticks = (duration_s / DT).round().max(1.0) as u64;
                    self.message = Some((text.clone(), self.ticks + duration_ticks));
                    updates.push(ScenarioUpdate::Message(text));
                }
                Action::SpawnHazard { hazard } => self.spawn_hazard(&hazard, drive),
            }
        }
        self.check_hazards(drive);
        self.last_input = input;
        let outcome = if self
            .def
            .end
            .max_collisions
            .is_some_and(|max| self.collisions > max)
        {
            Some(Outcome::Collisions)
        } else if self.step == self.def.steps.len() {
            Some(Outcome::Success)
        } else if self
            .def
            .end
            .time_limit_s
            .is_some_and(|limit| self.elapsed_s() >= limit)
        {
            Some(Outcome::TimeLimit)
        } else {
            None
        };
        if let Some(outcome) = outcome {
            self.finish(outcome);
            updates.push(ScenarioUpdate::Finished(outcome));
        }
        Some((report, updates))
    }

    /// 틱 결과와 입력으로 기어 오류·과도한 입력(과속·급제동·급조향)·비상 정지·충돌·시작 위치 복귀를 기록하고
    /// 충돌 수를 센다. 과도한 입력은 기준을 처음 넘은 틱(직전 틱은 기준 아래)에만 기록한다. 급제동·급조향의
    /// 속도는 틱 시작 속도, 과속은 틱 시작과 끝 속도로 본다.
    fn record_tick(
        &mut self,
        report: &TickReport,
        drive: &DriveSession,
        input: VehicleInput,
        speed_before: f32,
    ) {
        let speed_kmh = speed_before.abs() * 3.6;
        for result in &report.results {
            if !result.accepted && result.command.starts_with("gear_") {
                self.record(RecordKind::GearError {
                    command: result.command.clone(),
                    reason: result.reason.clone(),
                });
            }
        }
        let limits = self.def.record.clone();
        let speed_after_kmh = drive.state().speed_mps().abs() * 3.6;
        if speed_kmh <= limits.speed_limit_kmh && speed_after_kmh > limits.speed_limit_kmh {
            self.record(RecordKind::OverSpeed {
                speed_kmh: speed_after_kmh,
            });
        }
        if self.last_input.brake < limits.harsh_brake
            && input.brake >= limits.harsh_brake
            && speed_kmh >= limits.harsh_brake_kmh
            && !self.hazards.iter().any(|h| {
                limits.hazard_brake_grace_s > 0.0
                    && (self.ticks - h.spawn_tick) as f32 * DT <= limits.hazard_brake_grace_s
            })
        {
            self.record(RecordKind::HarshBrake {
                value: input.brake,
                speed_kmh,
            });
        }
        if self.last_input.steering.abs() < limits.harsh_steer
            && input.steering.abs() >= limits.harsh_steer
            && speed_kmh >= limits.harsh_steer_kmh
        {
            self.record(RecordKind::HarshSteer {
                value: input.steering,
                speed_kmh,
            });
        }
        if report.emergency_changed == Some(true) {
            self.record(RecordKind::EmergencyStop { speed_kmh });
        }
        if let Some(impact) = report.collided {
            self.collisions += 1;
            self.max_impact_delta_v_mps = self.max_impact_delta_v_mps.max(impact.delta_v_mps);
            self.record(RecordKind::Collision {
                speed_kmh: impact.speed_mps.abs() * 3.6,
                x_m: impact.x_m,
                z_m: impact.z_m,
                hazard: None,
            });
        }
        if report.course_reset {
            self.record(RecordKind::CourseReset);
        }
    }

    /// 위치 정지 조건이면 지금 차체 중심과 목표 중심까지의 오차(m)와 차체 중심을 돌려준다.
    fn stop_error(&self, condition: &Condition, drive: &DriveSession) -> Option<(f32, Vec2)> {
        let center = VEHICLE_FOOTPRINT.rect_at(drive.motion()).center;
        let target = match condition {
            Condition::StopIn { position_m, .. } => Vec2::from(*position_m),
            Condition::StopAtGoal { .. } => VEHICLE_FOOTPRINT.rect_at(&self.course.goal?).center,
            _ => return None,
        };
        Some((center.distance(target), center))
    }

    /// 보행자 대체 객체 `id`를 지금 틱에 등장시키고 등장 사건을 기록한다.
    fn spawn_hazard(&mut self, id: &str, drive: &DriveSession) {
        let Some(index) = self.def.hazards.iter().position(|hazard| hazard.id == id) else {
            return;
        };
        let start = Vec2::from(self.def.hazards[index].path_m[0]);
        let center = VEHICLE_FOOTPRINT.rect_at(drive.motion()).center;
        self.hazards.push(ActiveHazard {
            def: index,
            spawn_tick: self.ticks,
            reaction: PedestrianReaction::default(),
            reacted: false,
        });
        self.record(RecordKind::HazardAppeared {
            hazard: id.to_owned(),
            x_m: start.x,
            z_m: start.y,
            speed_kmh: drive.state().speed_mps().abs() * 3.6,
            distance_m: center.distance(start),
        });
    }

    /// 등장한 보행자 대체 객체마다 차체와 새로 겹쳤으면 충돌로 세고, 아직 제동하지 않았는데 제동 입력이
    /// 기준 이상이면 제동 시작(반응 시간)을 기록한다.
    fn check_hazards(&mut self, drive: &DriveSession) {
        let body = VEHICLE_FOOTPRINT.rect_at(drive.motion());
        let speed_kmh = drive.state().speed_mps().abs() * 3.6;
        let braking = drive.state().input().brake >= self.def.record.reaction_brake;
        for index in 0..self.hazards.len() {
            let active = self.hazards[index];
            let def = &self.def.hazards[active.def];
            let id = def.id.clone();
            let pose = def.pose_at(self.walked_m(&active));
            let started = pose.is_some_and(|(center, heading)| {
                self.hazards[index]
                    .reaction
                    .update(body, def.rect_at(center, heading))
            });
            let distance_m = pose.map_or(-1.0, |(center, _)| body.center.distance(center));
            if started {
                self.collisions += 1;
                self.record(RecordKind::Collision {
                    speed_kmh,
                    x_m: drive.motion().x_m,
                    z_m: drive.motion().z_m,
                    hazard: Some(id.clone()),
                });
            }
            if braking && !active.reacted {
                self.hazards[index].reacted = true;
                self.record(RecordKind::BrakeStart {
                    hazard: id,
                    reaction_s: (self.ticks - active.spawn_tick) as f32 * DT,
                    speed_kmh,
                    distance_m,
                });
            }
        }
    }

    /// 조건이 지금(틱 끝) 맞는지 판정한다. 위치는 차체 중심 기준이다.
    fn holds(&self, condition: &Condition, drive: &DriveSession) -> bool {
        let state = drive.state();
        let center = VEHICLE_FOOTPRINT.rect_at(drive.motion()).center;
        let within = |position_m: &[f32; 2], radius_m: f32| {
            center.distance(Vec2::from(*position_m)) <= radius_m
        };
        match condition {
            Condition::EngineOn {} => state.engine() == EngineState::Ready,
            Condition::EngineOff {} => state.engine() == EngineState::Off,
            Condition::Reversed { distance_m } => self.reversed_m >= *distance_m,
            Condition::Gear { gear } => state.gear() == gear.gear(),
            Condition::Stopped {} => state.is_stopped(),
            Condition::SpeedAtLeast { kmh } => state.speed_mps().abs() * 3.6 >= *kmh,
            Condition::Travel { distance_m } => self.travel_m >= *distance_m,
            Condition::CrossingApproach {
                crossing_z_m,
                lead_s,
            } => {
                let facing = drive.motion().heading_rad.cos();
                let approach_speed = state.speed_mps() * facing;
                let front_z = center.y - facing * VEHICLE_FOOTPRINT.length_m * 0.5;
                let remaining = front_z - crossing_z_m;
                approach_speed > 0.0 && remaining >= 0.0 && remaining <= approach_speed * lead_s
            }
            Condition::Reach {
                position_m,
                radius_m,
            } => within(position_m, *radius_m),
            Condition::StopIn {
                position_m,
                radius_m,
            } => state.is_stopped() && within(position_m, *radius_m),
            Condition::StopAtGoal { radius_m } => {
                state.is_stopped()
                    && self.course.goal.is_some_and(|goal| {
                        center.distance(VEHICLE_FOOTPRINT.rect_at(&goal).center) <= *radius_m
                    })
            }
            Condition::Elapsed { s } => self.elapsed_s() >= *s,
            Condition::StepDone { step } => self.def.steps[..self.step]
                .iter()
                .any(|done| &done.id == step),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenario::parse_scenario;
    use crate::scenario::tests::SAMPLE;
    use crate::vehicle::state::VehicleInput;
    use crate::world::CourseId;

    /// 시나리오 문자열로 training 코스 실행 상태와 세션을 만든다.
    fn start(text: &str) -> (ScenarioRun, DriveSession) {
        let def = parse_scenario(text).unwrap();
        let course = CourseId::parse(&def.course).unwrap().build();
        ScenarioRun::new(def, course, &VehicleConfig::default()).unwrap()
    }

    /// 수동 입력만 쓰는 장치 틱(장치 입력 없음).
    fn idle() -> DeviceTick {
        DeviceTick::default()
    }

    /// 진행 중인 동안 최대 `limit` 틱을 돌리고 일어난 일을 모은다.
    fn run_ticks(
        run: &mut ScenarioRun,
        drive: &mut DriveSession,
        limit: usize,
    ) -> Vec<ScenarioUpdate> {
        let mut updates = Vec::new();
        for _ in 0..limit {
            match run.tick(drive, &idle()) {
                Some((_, mut more)) => updates.append(&mut more),
                None => break,
            }
        }
        updates
    }

    /// 시작 조건(시동·D)이 적용되고, 시작 전에는 틱이 돌지 않는지 확인한다.
    #[test]
    fn briefing_applies_start_and_holds_still() {
        let (mut run, mut drive) = start(SAMPLE);
        assert_eq!(run.phase(), Phase::Briefing);
        assert!(drive.engine_on());
        assert_eq!(drive.state().gear(), Gear::Drive);
        drive.set_manual_input(VehicleInput {
            throttle: 1.0,
            ..VehicleInput::default()
        });
        assert!(run.tick(&mut drive, &idle()).is_none());
        assert_eq!(drive.tick_count(), 0);
        assert_eq!(run.elapsed_s(), 0.0);
    }

    /// 가속해 5 m 지나 첫 단계·이벤트, 제동 정지로 둘째 단계를 끝내 성공하는지 확인한다.
    #[test]
    fn steps_and_events_lead_to_success() {
        let (mut run, mut drive) = start(SAMPLE);
        run.control(Control::Start, &mut drive).unwrap();
        drive.set_manual_input(VehicleInput {
            throttle: 0.5,
            ..VehicleInput::default()
        });
        let mut updates = Vec::new();
        while run.steps_done() == 0 {
            updates.extend(run_ticks(&mut run, &mut drive, 1));
            assert!(run.elapsed_s() < 20.0, "5 m에 닿지 못함");
        }
        assert!(run.travel_m() >= 5.0);
        assert_eq!(
            updates,
            vec![
                ScenarioUpdate::StepDone(0),
                ScenarioUpdate::Message("잘했습니다".to_owned())
            ]
        );
        assert_eq!(run.message(), Some("잘했습니다"));
        assert_eq!(run.current_step().unwrap().id, "stop");
        drive.set_manual_input(VehicleInput {
            brake: 1.0,
            ..VehicleInput::default()
        });
        let updates = run_ticks(&mut run, &mut drive, 64 * 10);
        assert_eq!(
            updates,
            vec![
                ScenarioUpdate::StepDone(1),
                ScenarioUpdate::Finished(Outcome::Success)
            ]
        );
        assert_eq!(run.phase(), Phase::Finished(Outcome::Success));
        assert_eq!(run.step_done_times_s().len(), 2);
        let ticks = drive.tick_count();
        assert!(run.tick(&mut drive, &idle()).is_none(), "끝난 뒤에는 멈춤");
        assert_eq!(drive.tick_count(), ticks);
    }

    /// 일시정지 동안 차량·시간·메시지가 멈추고 계속하면 이어지는지 확인한다.
    #[test]
    fn pause_freezes_vehicle_and_clock() {
        let (mut run, mut drive) = start(SAMPLE);
        run.control(Control::Start, &mut drive).unwrap();
        drive.set_manual_input(VehicleInput {
            throttle: 0.5,
            ..VehicleInput::default()
        });
        run_ticks(&mut run, &mut drive, 64);
        run.control(Control::Pause, &mut drive).unwrap();
        let (motion, elapsed, travel) = (*drive.motion(), run.elapsed_s(), run.travel_m());
        for _ in 0..100 {
            assert!(run.tick(&mut drive, &idle()).is_none());
        }
        assert_eq!(*drive.motion(), motion);
        assert_eq!(run.elapsed_s(), elapsed);
        assert_eq!(run.travel_m(), travel);
        assert_eq!(
            run.control(Control::Pause, &mut drive),
            Err(ControlRejected)
        );
        assert_eq!(
            run.control(Control::Start, &mut drive),
            Err(ControlRejected)
        );
        run.control(Control::Resume, &mut drive).unwrap();
        run_ticks(&mut run, &mut drive, 1);
        assert!(run.travel_m() > travel);
    }

    /// 재시작하면 차량·시간·단계·이벤트가 처음으로 돌아가고 같은 입력이 같은 결과를 내는지 확인한다.
    #[test]
    fn restart_repeats_identically() {
        let (mut run, mut drive) = start(SAMPLE);
        let drive_once = |run: &mut ScenarioRun, drive: &mut DriveSession| {
            run.control(Control::Start, drive).unwrap();
            drive.set_manual_input(VehicleInput {
                throttle: 0.7,
                steering: 0.1,
                ..VehicleInput::default()
            });
            let updates = run_ticks(run, drive, 200);
            (updates, *drive.motion(), run.travel_m())
        };
        let first = drive_once(&mut run, &mut drive);
        run.control(Control::Restart, &mut drive).unwrap();
        assert_eq!(run.phase(), Phase::Briefing);
        assert_eq!(
            (run.steps_done(), run.elapsed_s(), run.message()),
            (0, 0.0, None)
        );
        assert_eq!(drive.tick_count(), 0);
        assert_eq!(drive.state().gear(), Gear::Drive);
        let second = drive_once(&mut run, &mut drive);
        assert_eq!(first, second);
    }

    /// 사용자가 끝내면 중단으로 끝나고, 끝난 뒤에는 재시작 말고는 받지 않는지 확인한다.
    #[test]
    fn end_aborts_and_only_restart_follows() {
        let (mut run, mut drive) = start(SAMPLE);
        run.control(Control::End, &mut drive).unwrap();
        assert_eq!(run.phase(), Phase::Finished(Outcome::Aborted));
        for control in [
            Control::Start,
            Control::Pause,
            Control::Resume,
            Control::End,
        ] {
            assert_eq!(run.control(control, &mut drive), Err(ControlRejected));
        }
        run.control(Control::Restart, &mut drive).unwrap();
        assert_eq!(run.phase(), Phase::Briefing);
    }

    /// 파일의 시간 제한 값만 바꿔도(코드 변경 없음) 실패 시각이 따라 바뀌는지 확인한다.
    #[test]
    fn time_limit_comes_from_file() {
        for limit in [1.0_f32, 2.5] {
            let text =
                SAMPLE.replacen("time_limit_s = 60.0", &format!("time_limit_s = {limit}"), 1);
            let (mut run, mut drive) = start(&text);
            run.control(Control::Start, &mut drive).unwrap();
            let updates = run_ticks(&mut run, &mut drive, 64 * 10);
            assert_eq!(updates, vec![ScenarioUpdate::Finished(Outcome::TimeLimit)]);
            assert!((run.elapsed_s() - limit).abs() <= DT, "{limit}");
        }
    }

    /// 허용 충돌 수를 넘으면 실패하는지 확인한다(training 앞쪽 끝 벽에 부딪힘).
    #[test]
    fn collisions_over_limit_fail() {
        let text = SAMPLE.replacen("distance_m = 5.0", "distance_m = 500.0", 1);
        let (mut run, mut drive) =
            start(&text.replacen("time_limit_s = 60.0", "time_limit_s = 120.0", 1));
        run.control(Control::Start, &mut drive).unwrap();
        drive.set_manual_input(VehicleInput {
            throttle: 1.0,
            ..VehicleInput::default()
        });
        let updates = run_ticks(&mut run, &mut drive, 64 * 120);
        assert_eq!(run.collisions(), 1);
        assert!(run.max_impact_delta_v_mps() > 0.0);
        assert_eq!(
            updates.last(),
            Some(&ScenarioUpdate::Finished(Outcome::Collisions))
        );
    }

    /// 시작 자세를 파일에서 바꾸면 세션이 그 자세에서 시작하고, 목표 없는 코스의 목표 조건은 거부되는지 확인한다.
    #[test]
    fn start_pose_and_goal_requirement() {
        let text = SAMPLE.replacen(
            "gear = \"D\"",
            "gear = \"D\"\nposition_m = [0.5, -3.0]\nheading_deg = 90.0",
            1,
        );
        let (_, drive) = start(&text);
        assert_eq!((drive.motion().x_m, drive.motion().z_m), (0.5, -3.0));
        assert!((drive.motion().heading_rad - std::f32::consts::FRAC_PI_2).abs() < 1e-6);

        let text = SAMPLE.replacen(
            "done = { kind = \"stopped\" }",
            "done = { kind = \"stop_at_goal\", radius_m = 3.0 }",
            1,
        );
        let def = parse_scenario(&text).unwrap();
        let error = ScenarioRun::new(def, CourseId::Training.build(), &VehicleConfig::default())
            .unwrap_err();
        assert!(error.to_string().contains("목표가 없어"), "{error}");
    }

    /// 조작 이름이 바뀌고 모르는 이름은 거부하는지 확인한다.
    #[test]
    fn control_names_parse() {
        assert_eq!(Control::parse("pause"), Some(Control::Pause));
        assert_eq!(Control::parse("stop"), None);
    }
}
