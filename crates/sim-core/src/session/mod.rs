//! 차량 한 대의 고정 간격 주행 세션(Godot 인터페이스 계약 v1 5-1의 3~7단계).
//!
//! Godot `SimVehicle`과 재생 시험 `SimReplay`가 같은 코드를 쓰도록, 명령 대기열·시작 위치 복귀·
//! 연속 입력·운동 모델·틱 번호와 틱 결과([`TickReport`])를 엔진 없이 처리한다.
//! 장치 입력 읽기(2단계)와 시그널 보내기(8단계)는 엔진 쪽이 한다.

pub mod replay;

use std::collections::VecDeque;

use crate::config::VehicleConfig;
use crate::input::ControlRequest;
use crate::vehicle::calibration::{CalibrationLog, CalibrationReadout};
use crate::vehicle::collision::{ContactState, Impact, VEHICLE_FOOTPRINT};
use crate::vehicle::collision::{ObstacleGrid, step_with_grid_on_grade};
use crate::vehicle::dynamics::{DynamicsParams, Motion};
use crate::vehicle::state::{EngineState, Gear, VehicleCommand, VehicleInput, VehicleState};
use crate::vehicle::suspension::{BodyMotion, SuspensionParams};
use crate::world::CourseDef;
use crate::world::course::ColliderKind;
use crate::world::elevation::RoadElevation;

/// 고정 시간 간격(s). Bevy `FixedUpdate` 64 Hz와 같다.
pub const DT: f32 = 1.0 / 64.0;
/// `send_command` 대기열 상한(계약 2절).
pub const QUEUE_LIMIT: usize = 16;
/// 정지하지 않은 상태에서 시작 위치 복귀를 거부할 때의 사유(계약 5-1 3단계).
pub const RESET_NOT_STOPPED: &str = "vehicle must be stopped";

/// 계약의 명령 이름 하나.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveCommand {
    /// 상태 머신 명령.
    Vehicle(VehicleCommand),
    /// 정지 상태에서 코스 시작 자세로 복귀.
    ResetCourse,
}

impl DriveCommand {
    /// 계약의 모든 명령(이름 검사·문서용 순서).
    pub const ALL: [DriveCommand; 8] = [
        DriveCommand::Vehicle(VehicleCommand::RequestGear(Gear::Park)),
        DriveCommand::Vehicle(VehicleCommand::RequestGear(Gear::Reverse)),
        DriveCommand::Vehicle(VehicleCommand::RequestGear(Gear::Neutral)),
        DriveCommand::Vehicle(VehicleCommand::RequestGear(Gear::Drive)),
        DriveCommand::Vehicle(VehicleCommand::ToggleEngine),
        DriveCommand::Vehicle(VehicleCommand::EngageEmergencyStop),
        DriveCommand::Vehicle(VehicleCommand::ReleaseEmergencyStop),
        DriveCommand::ResetCourse,
    ];

    /// 계약 이름(`"gear_park"` 등)을 명령으로 바꾼다. 모르는 이름이면 `None`.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|command| command.name() == name)
    }

    /// 계약 이름을 반환한다.
    pub fn name(self) -> &'static str {
        match self {
            DriveCommand::Vehicle(VehicleCommand::RequestGear(gear)) => match gear {
                Gear::Park => "gear_park",
                Gear::Reverse => "gear_reverse",
                Gear::Neutral => "gear_neutral",
                Gear::Drive => "gear_drive",
            },
            DriveCommand::Vehicle(VehicleCommand::ToggleEngine) => "engine_toggle",
            DriveCommand::Vehicle(VehicleCommand::EngageEmergencyStop) => "emergency_stop",
            DriveCommand::Vehicle(VehicleCommand::ReleaseEmergencyStop) => "emergency_release",
            DriveCommand::ResetCourse => "reset_course",
        }
    }
}

/// 명령이 들어온 곳(계약 시그널 인자 `source`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandSource {
    /// `send_command`(대기열).
    Api,
    /// 키보드·게임패드.
    Device,
}

impl CommandSource {
    /// 계약 이름(`"api"`, `"device"`)을 반환한다.
    pub fn name(self) -> &'static str {
        match self {
            CommandSource::Api => "api",
            CommandSource::Device => "device",
        }
    }
}

/// 명령 하나의 처리 결과(계약 `command_applied`/`command_rejected`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandResult {
    /// 계약 명령 이름. 장치의 서로 다른 기어 동시 요청은 `"gear_conflict"`다.
    pub command: String,
    pub source: CommandSource,
    pub accepted: bool,
    /// 거부 사유. 성공이면 빈 문자열.
    pub reason: String,
}

/// 엔진 쪽이 2단계에서 만든 이번 틱의 장치 입력.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DeviceTick {
    /// 장치 연속 입력. `None`이면 마지막 수동 입력(`set_manual_input`)을 쓴다.
    pub input: Option<VehicleInput>,
    /// 합치기 규칙(`input::command_requests`)을 거친 장치 명령 요청.
    pub requests: Vec<ControlRequest>,
    /// 장치의 시작 위치 복귀 요청(비상 정지 키가 눌려 있지 않을 때만).
    pub reset: bool,
}

/// 틱 하나의 결과. 엔진 쪽이 8단계에서 시그널로 바꾼다.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TickReport {
    /// 방금 끝난 틱 번호(첫 틱이 1).
    pub tick: u64,
    /// 처리 순서대로의 명령 결과.
    pub results: Vec<CommandResult>,
    /// 틱 시작과 끝 기어가 다르면 끝 값.
    pub gear_changed: Option<Gear>,
    /// 틱 시작과 끝 시동(OFF가 아님)이 다르면 끝 값.
    pub engine_changed: Option<bool>,
    /// 틱 시작과 끝 비상 정지가 다르면 끝 값.
    pub emergency_changed: Option<bool>,
    /// 이번 틱에 시작 위치 복귀가 한 번 이상 성공함.
    pub course_reset: bool,
    /// 이번 틱에 새로 시작된 충돌.
    pub collided: Option<Impact>,
}

/// 대기열이 가득 차 명령을 받지 않음.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueueFull;

/// 차량 한 대의 주행 세션.
#[derive(Debug, Clone)]
pub struct DriveSession {
    soft_ground: crate::world::road_surface::SoftGround,
    course: CourseDef,
    /// 충돌 경계와 그 격자 색인(4-6). 한 단계 검사 대상을 닿을 수 있는 장애물로 줄인다(결과는 전체 검사와 같음).
    obstacles: ObstacleGrid,
    params: DynamicsParams,
    state: VehicleState,
    motion: Motion,
    elevation: Option<RoadElevation>,
    contact: ContactState,
    queue: VecDeque<DriveCommand>,
    manual: VehicleInput,
    tick: u64,
    /// 제동·가속 보정 시험 측정(2-5). 주행 결과에는 영향을 주지 않는다.
    calibration: CalibrationLog,
    /// 마지막 충돌과 그 틱 번호(2-7). 화면이 충격 크기를 잠시 보이는 데 쓴다.
    last_impact: Option<(u64, Impact)>,
    /// 서스펜션 설정(2-8).
    suspension: SuspensionParams,
    /// 차체 움직임(2-8). 보이는 움직임만이며 주행 결과에 영향을 주지 않는다.
    body: BodyMotion,
}

impl DriveSession {
    /// 코스와 차량 설정으로 초기 상태(시동 OFF, P, 비상 정지 없음, 코스 시작 자세, 틱 0)의 세션을 만든다.
    pub fn new(course: CourseDef, config: &VehicleConfig) -> Self {
        // 연석은 종류와 속력에 상관없이 차가 넘어갈 수 있다(사용자 결정 2026-12-18). 벽·가벽·장애물만 막는다.
        let low_curbs = course
            .colliders
            .iter()
            .map(|collider| matches!(collider.kind, ColliderKind::Curb | ColliderKind::LowCurb))
            .collect();
        let obstacles = ObstacleGrid::with_low_curbs(course.collision_rects(), low_curbs);
        let motion = course.start;
        let state = VehicleState::new(config.state_machine.stop_threshold_mps);
        let mut calibration = CalibrationLog::default();
        calibration.restart_from(&state, &motion);
        Self {
            soft_ground: crate::world::road_surface::SoftGround::new(&course.strips, &course.areas),
            course,
            obstacles,
            params: config.dynamics.clone(),
            state,
            motion,
            elevation: None,
            contact: ContactState::default(),
            queue: VecDeque::new(),
            manual: VehicleInput::default(),
            tick: 0,
            calibration,
            last_impact: None,
            suspension: config.suspension.clone(),
            body: BodyMotion::default(),
        }
    }

    /// 차량 운동 설정(축간거리·최대 조향각 등).
    pub fn params(&self) -> &DynamicsParams {
        &self.params
    }

    /// 주행과 화면이 함께 사용할 코스 고도를 설정한다.
    pub fn set_elevation(&mut self, elevation: Option<RoadElevation>) {
        self.elevation = elevation;
    }

    /// 코스 고도 자료를 반환한다.
    pub fn elevation(&self) -> Option<&RoadElevation> {
        self.elevation.as_ref()
    }

    /// 코스 정의를 반환한다.
    pub fn course(&self) -> &CourseDef {
        &self.course
    }

    /// 상태 머신(시동·기어·속도)을 반환한다.
    pub fn state(&self) -> &VehicleState {
        &self.state
    }

    /// 자세·바퀴 조향각을 반환한다.
    pub fn motion(&self) -> &Motion {
        &self.motion
    }

    /// 장애물 접촉 상태를 반환한다.
    pub fn contact(&self) -> &ContactState {
        &self.contact
    }

    /// 차체 움직임(피치·롤·상하, 2-8)을 반환한다.
    pub fn body(&self) -> &BodyMotion {
        &self.body
    }

    /// 마지막 충돌(틱 번호, 충돌 정보)을 반환한다. 아직 없거나 시작 위치로 복귀한 뒤면 `None`.
    pub fn last_impact(&self) -> Option<(u64, Impact)> {
        self.last_impact
    }

    /// 보정 측정 기록을 반환한다.
    pub fn calibration(&self) -> &CalibrationLog {
        &self.calibration
    }

    /// 현재 상태로 보정 표시값(회전반경·예상 정지거리·시험 결과)을 만든다.
    pub fn calibration_readout(&self) -> CalibrationReadout {
        CalibrationReadout::new(&self.state, &self.motion, &self.params, &self.calibration)
    }

    /// 처리를 마친 틱 수를 반환한다.
    pub fn tick_count(&self) -> u64 {
        self.tick
    }

    /// 시동이 OFF가 아닌지(비상 정지 포함) 반환한다.
    pub fn engine_on(&self) -> bool {
        self.state.engine() != EngineState::Off
    }

    /// 비상 정지 중인지 반환한다.
    pub fn emergency_active(&self) -> bool {
        self.state.engine() == EngineState::EmergencyStop
    }

    /// 다음 틱 대기열에 명령을 넣는다. 상한([`QUEUE_LIMIT`])을 넘으면 넣지 않는다.
    pub fn enqueue(&mut self, command: DriveCommand) -> Result<(), QueueFull> {
        if self.queue.len() >= QUEUE_LIMIT {
            return Err(QueueFull);
        }
        self.queue.push_back(command);
        Ok(())
    }

    /// 대기열의 명령을 모두 버린다(화면 이탈 등).
    pub fn clear_queue(&mut self) {
        self.queue.clear();
    }

    /// 수동 연속 입력을 바꾼다. 범위 밖·NaN은 잘라서 다음 틱부터 쓴다(래치).
    pub fn set_manual_input(&mut self, input: VehicleInput) {
        self.manual = input.sanitized();
    }

    /// 마지막 수동 입력을 반환한다.
    pub fn manual_input(&self) -> VehicleInput {
        self.manual
    }

    /// 첫 틱 전에 상태 머신 명령을 바로 적용한다(시나리오 시작 조건, 5-1). 틱 결과·시그널은 만들지 않는다.
    /// 첫 틱 뒤에 부르거나 명령이 거부되면 오류 문구를 돌려주고 상태는 그대로 둔다.
    pub fn apply_before_start(&mut self, command: VehicleCommand) -> Result<(), String> {
        if self.tick > 0 {
            return Err("session already started".to_owned());
        }
        self.state
            .apply(command)
            .map_err(|error| error.to_string())?;
        self.calibration.restart_from(&self.state, &self.motion);
        Ok(())
    }

    /// 고정 간격 한 틱을 처리한다(계약 5-1 3~7단계).
    ///
    /// 대기열 명령을 들어온 순서대로, 그다음 장치 명령·장치 복귀 요청을 처리한다. 각 명령은 틱 시작
    /// 속도로 판정된다(복귀 성공 시에는 속도 0). 그 뒤 연속 입력을 확정하고 운동 모델을 [`DT`]만큼 한 번 돌린다.
    pub fn tick(&mut self, device: &DeviceTick) -> TickReport {
        let gear_before = self.state.gear();
        let engine_before = self.engine_on();
        let emergency_before = self.emergency_active();
        let mut report = TickReport::default();

        while let Some(command) = self.queue.pop_front() {
            let result = self.apply(command, CommandSource::Api, &mut report);
            report.results.push(result);
        }
        for request in &device.requests {
            let result = match request {
                ControlRequest::Command(command) => self.apply(
                    DriveCommand::Vehicle(*command),
                    CommandSource::Device,
                    &mut report,
                ),
                ControlRequest::GearConflict(gears) => CommandResult {
                    command: "gear_conflict".to_owned(),
                    source: CommandSource::Device,
                    accepted: false,
                    reason: format!("simultaneous gear keys ({})", gear_names(gears)),
                },
            };
            report.results.push(result);
        }
        if device.reset {
            let result = self.apply(
                DriveCommand::ResetCourse,
                CommandSource::Device,
                &mut report,
            );
            report.results.push(result);
        }

        self.state.set_input(device.input.unwrap_or(self.manual));
        let grade = self.elevation.as_ref().map_or(0.0, |elevation| {
            let (x, z) = self.motion.forward();
            elevation.grade(
                glam::Vec2::new(self.motion.x_m, self.motion.z_m),
                glam::Vec2::new(x, z),
            )
        });
        let mut surface_params = self.params.clone();
        surface_params.rolling_resistance_coeff += self
            .soft_ground
            .resistance(glam::Vec2::new(self.motion.x_m, self.motion.z_m));
        report.collided = step_with_grid_on_grade(
            &mut self.state,
            &mut self.motion,
            &surface_params,
            DT,
            &VEHICLE_FOOTPRINT,
            &self.obstacles,
            &mut self.contact,
            grade,
        );
        self.calibration.observe(
            &self.state,
            &self.motion,
            &self.params,
            self.contact.blocked,
            DT,
        );
        self.body.update(
            &self.suspension,
            &self.params,
            self.state.speed_mps(),
            &self.motion,
            DT,
        );
        self.tick += 1;
        report.tick = self.tick;
        if let Some(hit) = report.collided {
            self.last_impact = Some((self.tick, hit));
            self.stop_on_impact(&hit);
        }

        let gear_after = self.state.gear();
        report.gear_changed = (gear_after != gear_before).then_some(gear_after);
        let engine_after = self.engine_on();
        report.engine_changed = (engine_after != engine_before).then_some(engine_after);
        let emergency_after = self.emergency_active();
        report.emergency_changed = (emergency_after != emergency_before).then_some(emergency_after);
        report
    }

    /// 충돌 속도 변화가 설정값([`DynamicsParams::impact_emergency_delta_v_mps`]) 이상이면 비상 정지를 건다(2-7, 임시 규칙).
    /// 설정이 0(기본)이거나 시동이 꺼져 있으면 아무것도 하지 않는다. 결과는 이 틱의 `emergency_changed`로 보인다.
    fn stop_on_impact(&mut self, hit: &Impact) {
        let threshold = self.params.impact_emergency_delta_v_mps;
        if threshold > 0.0 && hit.delta_v_mps >= threshold && self.engine_on() {
            // 시동이 켜져 있으면 비상 정지는 거부되지 않는다.
            let _ = self.state.apply(VehicleCommand::EngageEmergencyStop);
        }
    }

    /// 명령 하나를 적용하고 결과를 만든다. 복귀가 성공하면 `report.course_reset`을 켠다.
    fn apply(
        &mut self,
        command: DriveCommand,
        source: CommandSource,
        report: &mut TickReport,
    ) -> CommandResult {
        let outcome = match command {
            DriveCommand::Vehicle(vehicle_command) => self
                .state
                .apply(vehicle_command)
                .map(|_| ())
                .map_err(|error| error.to_string()),
            DriveCommand::ResetCourse => self.reset_to_start(),
        };
        if outcome.is_ok() && command == DriveCommand::ResetCourse {
            report.course_reset = true;
        }
        CommandResult {
            command: command.name().to_owned(),
            source,
            accepted: outcome.is_ok(),
            reason: outcome.err().unwrap_or_default(),
        }
    }

    /// 정지 상태면 자세·속도·조향각·접촉·마지막 충돌·차체 움직임을 코스 시작값으로 되돌리고 진행 중인 보정 시험을 버린다.
    /// 끝난 보정 결과·기어·시동·비상 정지·수동 입력·대기열은 그대로 둔다.
    fn reset_to_start(&mut self) -> Result<(), String> {
        if !self.state.is_stopped() {
            return Err(RESET_NOT_STOPPED.to_owned());
        }
        self.state.set_speed_mps(0.0);
        self.motion = self.course.start;
        self.contact = ContactState::default();
        self.last_impact = None;
        self.body.reset();
        self.calibration.restart_from(&self.state, &self.motion);
        Ok(())
    }
}

/// 기어 목록을 `R+D` 같은 표시 문자열로 만든다.
fn gear_names(gears: &[Gear]) -> String {
    let names: Vec<&str> = gears
        .iter()
        .map(|gear| match gear {
            Gear::Park => "P",
            Gear::Reverse => "R",
            Gear::Neutral => "N",
            Gear::Drive => "D",
        })
        .collect();
    names.join("+")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::CourseId;

    /// 기본 설정의 training 코스 세션을 만든다.
    fn session() -> DriveSession {
        DriveSession::new(CourseId::Training.build(), &VehicleConfig::default())
    }

    /// 가속 입력.
    fn throttle(value: f32) -> VehicleInput {
        VehicleInput {
            throttle: value,
            ..VehicleInput::default()
        }
    }

    /// 시동·D로 출발해 가속을 밟은 채 첫 충돌까지 달린다. 충돌한 틱의 결과를 반환한다(60초 안에 없으면 실패).
    fn drive_into_obstacle(session: &mut DriveSession) -> TickReport {
        for command in [
            VehicleCommand::ToggleEngine,
            VehicleCommand::RequestGear(Gear::Drive),
        ] {
            session.enqueue(DriveCommand::Vehicle(command)).unwrap();
        }
        session.set_manual_input(throttle(1.0));
        for _ in 0..64 * 60 {
            let report = session.tick(&DeviceTick::default());
            if report.collided.is_some() {
                return report;
            }
        }
        panic!("never hit an obstacle");
    }

    /// 충돌하면 마지막 충돌로 기록되고(2-7), 기본 설정에서는 비상 정지가 걸리지 않으며,
    /// 시작 위치 복귀 뒤에는 지워지는지 확인한다.
    #[test]
    fn impact_is_kept_without_emergency_by_default() {
        let mut session = session();
        assert_eq!(session.last_impact(), None);
        let report = drive_into_obstacle(&mut session);
        let hit = report.collided.unwrap();
        assert_eq!(session.last_impact(), Some((report.tick, hit)));
        assert!(hit.delta_v_mps > 0.0 && hit.impulse_ns > 0.0, "{hit:?}");
        assert!(!session.emergency_active());
        assert_eq!(report.emergency_changed, None);

        session.set_manual_input(VehicleInput {
            brake: 1.0,
            ..VehicleInput::default()
        });
        while !session.state().is_stopped() {
            session.tick(&DeviceTick::default());
        }
        session.enqueue(DriveCommand::ResetCourse).unwrap();
        assert!(session.tick(&DeviceTick::default()).course_reset);
        assert_eq!(session.last_impact(), None);
    }

    /// 충돌 비상 정지 설정(2-7, 임시 규칙)을 켜면 속도 변화가 설정값 이상인 충돌 틱에 비상 정지가 걸리고,
    /// 설정값이 충돌보다 크면 걸리지 않는지 확인한다.
    #[test]
    fn impact_over_threshold_engages_emergency_stop() {
        let mut config = VehicleConfig::default();
        config.dynamics.impact_emergency_delta_v_mps = 0.1;
        let mut session = DriveSession::new(CourseId::Training.build(), &config);
        let report = drive_into_obstacle(&mut session);
        assert!(report.collided.unwrap().delta_v_mps >= 0.1);
        assert_eq!(report.emergency_changed, Some(true));
        assert!(session.emergency_active());

        config.dynamics.impact_emergency_delta_v_mps = 1000.0;
        let mut session = DriveSession::new(CourseId::Training.build(), &config);
        let report = drive_into_obstacle(&mut session);
        assert_eq!(report.emergency_changed, None);
        assert!(!session.emergency_active());
    }

    /// 서스펜션(2-8)을 켜도 끈 것과 평면 주행 결과(자세·속도·충돌)가 틱마다 비트 단위로 같고,
    /// 켠 쪽만 차체가 움직이며 제동하면 앞이 숙여지는지 확인한다.
    #[test]
    fn suspension_does_not_change_driving() {
        let mut off = VehicleConfig::default();
        off.suspension.enabled = false;
        let mut sessions = [
            DriveSession::new(CourseId::Training.build(), &VehicleConfig::default()),
            DriveSession::new(CourseId::Training.build(), &off),
        ];
        let inputs = [
            (64 * 3, throttle(1.0)),
            // 연석은 넘어가므로 코스 안에 남아 끝 벽에 닿도록 조향은 작게 준다.
            (
                64,
                VehicleInput {
                    steering: 0.05,
                    throttle: 0.5,
                    ..VehicleInput::default()
                },
            ),
            (
                32,
                VehicleInput {
                    brake: 1.0,
                    ..VehicleInput::default()
                },
            ),
            (64 * 20, throttle(1.0)),
        ];
        let mut braking_pitch = 0.0f32;
        let mut collided = false;
        for session in &mut sessions {
            for command in [
                VehicleCommand::ToggleEngine,
                VehicleCommand::RequestGear(Gear::Drive),
            ] {
                session.enqueue(DriveCommand::Vehicle(command)).unwrap();
            }
        }
        for (ticks, input) in inputs {
            for session in &mut sessions {
                session.set_manual_input(input);
            }
            for _ in 0..ticks {
                let reports = sessions
                    .each_mut()
                    .map(|session| session.tick(&DeviceTick::default()));
                assert_eq!(reports[0], reports[1]);
                assert_eq!(sessions[0].motion(), sessions[1].motion());
                assert_eq!(sessions[0].state(), sessions[1].state());
                collided |= reports[0].collided.is_some();
                if input.brake > 0.0 {
                    braking_pitch = braking_pitch.max(sessions[0].body().pitch_rad);
                }
            }
        }
        assert!(collided, "the run should include a collision");
        assert!(braking_pitch > 0.005, "{braking_pitch}");
        assert_eq!(*sessions[1].body(), BodyMotion::default());
    }

    /// 계약 이름과 명령이 서로 바뀌고, 모르는 이름은 거부하는지 확인한다.
    #[test]
    fn command_names_round_trip() {
        for command in DriveCommand::ALL {
            assert_eq!(DriveCommand::parse(command.name()), Some(command));
        }
        assert_eq!(DriveCommand::parse("gear_sport"), None);
    }

    /// 대기열 명령은 다음 틱에 처리되고, 상태 변화는 틱 끝 값으로 한 번만 보고되는지 확인한다.
    #[test]
    fn queued_commands_apply_on_next_tick_with_net_state_changes() {
        let mut session = session();
        session
            .enqueue(DriveCommand::Vehicle(VehicleCommand::ToggleEngine))
            .unwrap();
        assert!(!session.engine_on());
        let report = session.tick(&DeviceTick::default());
        assert_eq!(report.tick, 1);
        assert_eq!(report.engine_changed, Some(true));
        assert_eq!(report.results[0].command, "engine_toggle");
        assert!(report.results[0].accepted);

        for gear in [Gear::Drive, Gear::Reverse, Gear::Park] {
            session
                .enqueue(DriveCommand::Vehicle(VehicleCommand::RequestGear(gear)))
                .unwrap();
        }
        let report = session.tick(&DeviceTick::default());
        assert_eq!(report.results.len(), 3);
        assert!(report.results.iter().all(|result| result.accepted));
        assert_eq!(
            report.gear_changed, None,
            "P -> D -> R -> P has no net change"
        );
    }

    /// 거부된 명령이 사유와 함께 보고되고, 대기열 상한을 넘으면 받지 않는지 확인한다.
    #[test]
    fn rejected_command_and_queue_limit() {
        let mut session = session();
        session
            .enqueue(DriveCommand::Vehicle(VehicleCommand::RequestGear(
                Gear::Drive,
            )))
            .unwrap();
        let report = session.tick(&DeviceTick::default());
        assert!(!report.results[0].accepted);
        assert_eq!(report.results[0].reason, "engine is off");
        assert_eq!(report.results[0].source, CommandSource::Api);

        for _ in 0..QUEUE_LIMIT {
            session.enqueue(DriveCommand::ResetCourse).unwrap();
        }
        assert_eq!(session.enqueue(DriveCommand::ResetCourse), Err(QueueFull));
    }

    /// 움직이는 동안 복귀는 거부되고, 정지 후에는 자세만 되돌리고 기어·시동은 유지하는지 확인한다.
    #[test]
    fn reset_requires_stop_and_keeps_gear_and_engine() {
        let mut session = session();
        session
            .enqueue(DriveCommand::Vehicle(VehicleCommand::ToggleEngine))
            .unwrap();
        session
            .enqueue(DriveCommand::Vehicle(VehicleCommand::RequestGear(
                Gear::Drive,
            )))
            .unwrap();
        session.set_manual_input(throttle(1.0));
        for _ in 0..64 {
            session.tick(&DeviceTick::default());
        }
        assert!(session.state().speed_mps() > 0.5);
        session.enqueue(DriveCommand::ResetCourse).unwrap();
        let report = session.tick(&DeviceTick::default());
        assert!(!report.course_reset);
        assert_eq!(report.results[0].reason, RESET_NOT_STOPPED);

        session.set_manual_input(VehicleInput {
            brake: 1.0,
            ..VehicleInput::default()
        });
        for _ in 0..640 {
            session.tick(&DeviceTick::default());
        }
        assert!(session.state().is_stopped());
        session.enqueue(DriveCommand::ResetCourse).unwrap();
        let report = session.tick(&DeviceTick::default());
        assert!(report.course_reset);
        assert_eq!(session.state().gear(), Gear::Drive);
        assert!(session.engine_on());
        let start = session.course().start;
        assert_eq!(
            (session.motion().x_m, session.motion().z_m),
            (start.x_m, start.z_m)
        );
    }

    /// 보정 코스에서 가속·제동 시험이 틱마다 측정되고, 복귀 뒤에도 끝난 결과는 남아 같은 출발점에서
    /// 다시 시험할 수 있는지 확인한다(Bevy `brake_trial_repeats_from_start_pose`를 옮김).
    #[test]
    fn calibration_trials_repeat_from_start_pose() {
        let mut session =
            DriveSession::new(CourseId::Calibration.build(), &VehicleConfig::default());
        session
            .enqueue(DriveCommand::Vehicle(VehicleCommand::ToggleEngine))
            .unwrap();
        session
            .enqueue(DriveCommand::Vehicle(VehicleCommand::RequestGear(
                Gear::Drive,
            )))
            .unwrap();
        let brake = VehicleInput {
            brake: 1.0,
            ..VehicleInput::default()
        };
        for round in 1..=2 {
            session.set_manual_input(throttle(1.0));
            for _ in 0..64 * 3 {
                session.tick(&DeviceTick::default());
            }
            session.set_manual_input(brake);
            for _ in 0..64 * 5 {
                session.tick(&DeviceTick::default());
            }
            assert!(session.state().is_stopped());
            let readout = session.calibration_readout();
            assert_eq!(readout.trials, (round, round), "round {round}");
            let stop = readout.last_stop.expect("brake trial should finish");
            assert!(stop.distance_m > 0.0 && !stop.emergency, "{stop:?}");

            session.enqueue(DriveCommand::ResetCourse).unwrap();
            assert!(session.tick(&DeviceTick::default()).course_reset);
            assert_eq!(session.calibration().active(), None);
            assert_eq!(session.calibration().last_stop(), Some(stop));
        }
    }

    /// 장치 입력이 있으면 수동 입력 대신 쓰고, 장치 기어 충돌은 `gear_conflict`로 거부되는지 확인한다.
    #[test]
    fn device_input_and_gear_conflict() {
        let mut session = session();
        session.set_manual_input(throttle(1.0));
        let report = session.tick(&DeviceTick {
            input: Some(VehicleInput::default()),
            requests: vec![ControlRequest::GearConflict(vec![
                Gear::Reverse,
                Gear::Drive,
            ])],
            reset: false,
        });
        assert_eq!(session.state().input(), VehicleInput::default());
        assert_eq!(report.results[0].command, "gear_conflict");
        assert_eq!(report.results[0].source, CommandSource::Device);
        assert_eq!(report.results[0].reason, "simultaneous gear keys (R+D)");
    }
}
