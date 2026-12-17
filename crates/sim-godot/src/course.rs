//! 코스 형상을 Godot 사전으로 바꾸는 `SimCourse`(인터페이스 계약 3절).
//!
//! 형상 계산은 `sim-core`가 하고, 여기서는 (x, z) 지면 좌표를 `Vector3(x, 0, z)`로 옮겨 담기만 한다.

use std::panic::{AssertUnwindSafe, catch_unwind};

use glam::Vec2;
use godot::prelude::*;
use sim_core::vehicle::GroundRect;
use sim_core::world::course::{ColliderKind, CourseDef, CourseId, MarkingKind, StripKind};
use sim_core::world::map_patch::{PATCH_DIR, PatchAudience};
use sim_core::world::route_guidance::TurnKind;
use sim_core::world::{course_files, map};

use crate::paths::{repo_path, repo_root, resolve_user_path};

/// 지면 좌표 (x, z)를 높이 0인 Godot 3차원 좌표로 바꾼다.
fn ground(point: Vec2) -> Vector3 {
    Vector3::new(point.x, 0.0, point.y)
}

/// 지면 점 목록을 `PackedVector3Array`로 바꾼다.
fn ground_points(points: &[Vec2]) -> PackedVector3Array {
    points.iter().map(|point| ground(*point)).collect()
}

/// 지면 직사각형을 계약의 `Rect` 사전(중심, 전체 크기, +Y yaw)으로 바꾼다.
fn rect_dict(rect: &GroundRect) -> VarDictionary {
    vdict! {
        "center" => ground(rect.center),
        "size" => Vector2::new(rect.half_size.x * 2.0, rect.half_size.y * 2.0),
        "heading_rad" => rect.heading_rad,
    }
}

/// 띠 종류의 계약 이름을 반환한다.
fn strip_kind(kind: StripKind) -> &'static str {
    match kind {
        StripKind::Road => "road",
        StripKind::EdgeLine => "edge_line",
    }
}

/// 노면 표시 종류의 계약 이름을 반환한다.
fn marking_kind(kind: MarkingKind) -> &'static str {
    match kind {
        MarkingKind::EdgeLine => "edge_line",
        MarkingKind::StopLine => "stop_line",
    }
}

/// 충돌 경계 종류의 계약 이름을 반환한다.
fn collider_kind(kind: ColliderKind) -> &'static str {
    match kind {
        ColliderKind::Curb | ColliderKind::LowCurb => "curb",
        ColliderKind::Wall => "wall",
        ColliderKind::Barrier => "barrier",
        ColliderKind::Obstacle => "obstacle",
    }
}

/// HUD와 미니맵이 공통으로 사용하는 회전 종류의 계약 이름을 반환한다.
fn turn_kind(kind: TurnKind) -> &'static str {
    match kind {
        TurnKind::Straight => "straight",
        TurnKind::Left => "left",
        TurnKind::Right => "right",
        TurnKind::UTurn => "u_turn",
        TurnKind::Roundabout { .. } => "roundabout",
    }
}

/// 검사를 통과한 코스 정의를 계약 3절의 성공 사전으로 바꾼다. 빈 목록 키도 항상 넣는다.
pub fn course_dict(course: &CourseDef) -> VarDictionary {
    let notices: PackedStringArray = course
        .notices
        .iter()
        .map(|notice| GString::from(crate::korean::course_notice(notice).as_str()))
        .collect();
    let surfaces: VarArray = course
        .surfaces
        .iter()
        .map(|rect| rect_dict(rect).to_variant())
        .collect();
    let strips: VarArray = course
        .strips
        .iter()
        .map(|strip| {
            vdict! {
                "kind" => strip_kind(strip.kind),
                "surface" => strip.surface.name(),
                "left" => &ground_points(&strip.left),
                "right" => &ground_points(&strip.right),
            }
            .to_variant()
        })
        .collect();
    let areas: VarArray = course
        .areas
        .iter()
        .map(|area| {
            vdict! {
                "center" => ground(area.center),
                "surface" => area.surface.name(),
                "boundary" => &ground_points(&area.boundary),
            }
            .to_variant()
        })
        .collect();
    let markings: VarArray = course
        .markings
        .iter()
        .map(|marking| {
            vdict! {
                "kind" => marking_kind(marking.kind),
                "rect" => &rect_dict(&marking.rect),
            }
            .to_variant()
        })
        .collect();
    let colliders: VarArray = course
        .colliders
        .iter()
        .filter(|collider| collider.height_m > 0.0)
        .map(|collider| {
            vdict! {
                "kind" => collider_kind(collider.kind),
                "rect" => &rect_dict(&collider.rect),
                "height_m" => collider.height_m,
            }
            .to_variant()
        })
        .collect();
    let buildings: VarArray = course
        .buildings
        .iter()
        .map(|building| {
            let footprint = ground_points(&building.footprint);
            vdict! {
                "id" => building.id.as_str(),
                "name" => building.name.as_str(),
                "kind" => building.kind.as_str(),
                "facade" => building.facade,
                "levels" => i64::from(building.levels),
                "height_m" => building.height_m,
                "is_estimated" => building.is_estimated,
                "footprint" => &footprint,
            }
            .to_variant()
        })
        .collect();
    let guidance = &course.route_guidance;
    let distances: PackedFloat32Array = guidance.distances_m.iter().copied().collect();
    let turns: VarArray = guidance
        .turns
        .iter()
        .map(|turn| {
            vdict! {
                "position" => ground(turn.point),
                "distance_m" => turn.distance_m,
                "kind" => turn_kind(turn.kind),
                "exit" => match turn.kind {
                    TurnKind::Roundabout { exit } => i64::from(exit),
                    _ => 0,
                },
            }
            .to_variant()
        })
        .collect();
    vdict! {
        "ok" => true,
        "error" => "",
        "name" => course.name.as_str(),
        "notices" => &notices,
        "start" => &vdict! {
            "position" => Vector3::new(course.start.x_m, 0.0, course.start.z_m),
            "heading_rad" => course.start.heading_rad,
        },
        "goal" => &course.goal.map_or_else(VarDictionary::new, |goal| vdict! {
            "position" => Vector3::new(goal.x_m, 0.0, goal.z_m),
            "heading_rad" => goal.heading_rad,
        }),
        "surfaces" => &surfaces,
        "strips" => &strips,
        "areas" => &areas,
        "markings" => &markings,
        "colliders" => &colliders,
        "buildings" => &buildings,
        "route" => &vdict! {
            "points" => &ground_points(&guidance.points),
            "distances_m" => &distances,
        },
        "turns" => &turns,
    }
}

/// 계약 3절의 실패 사전(`ok`, `error`만)을 만든다.
pub fn failure_dict(error: &str) -> VarDictionary {
    vdict! { "ok" => false, "error" => error }
}

/// 패닉 내용에서 사람이 읽을 문구를 꺼낸다.
pub fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_owned()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "알 수 없는 패닉".to_owned()
    }
}

/// 코스 이름으로 형상을 만들고 계약 검사를 한다. 실패하면 사람이 읽는 한국어 사유를 돌려준다.
///
/// 이름은 개발 코스(`training`·`calibration`) 또는 지도 코스 `map:<파일 경로>`(계약 v1.2, 상대 경로는 저장소 루트 기준)다.
/// 지도 코스는 Bevy `--course map:<파일>`과 같은 `sim_core::world::map::load_map_course`로 만든다.
/// 패닉도 잡아서 `"내부 오류: ..."` 사유로 바꾼다(계약 6절).
pub fn build_course(name: &str) -> Result<CourseDef, String> {
    build_course_with_patch_dir(name, &repo_path(PATCH_DIR))
}

/// [`build_course`]와 같되 지역 보정 경로가 참조할 보정 폴더를 명시한다(격리된 자동 시험·개발 자료용).
pub fn build_course_with_patch_dir(
    name: &str,
    patch_dir: &std::path::Path,
) -> Result<CourseDef, String> {
    let course = if let Some(path) = name.trim().strip_prefix("map:") {
        let path = path.trim();
        if path.is_empty() {
            return Err(
                "지도 코스 파일 경로가 비어 있습니다: \"map:<파일>\" 형식으로 지정하세요"
                    .to_owned(),
            );
        }
        let path = resolve_user_path(path);
        catch_unwind(AssertUnwindSafe(|| {
            map::load_map_course_with_patch_dir(&path, patch_dir, PatchAudience::Distribution)
        }))
        .map_err(|payload| format!("내부 오류: {}", panic_message(payload.as_ref())))?
        .map_err(|error| format!("지도 코스를 열 수 없습니다: {error}"))?
    } else {
        let id = CourseId::parse(name).ok_or_else(|| {
            format!(
                "알 수 없는 코스 이름입니다: \"{name}\" (training, calibration, map:<파일> 중 하나)"
            )
        })?;
        catch_unwind(AssertUnwindSafe(|| id.build()))
            .map_err(|payload| format!("내부 오류: {}", panic_message(payload.as_ref())))?
    };
    course.validate().map_err(|error| error.to_string())?;
    Ok(course)
}

/// 차량 없이 코스 형상만 필요할 때 쓰는 정적 함수 모음(메뉴 미리보기 등).
#[derive(GodotClass)]
#[class(no_init, base = RefCounted)]
pub struct SimCourse {}

#[godot_api]
impl SimCourse {
    /// 코스 이름(`"training"`, `"calibration"`, `"map:<파일>"`)으로 형상 사전을 만든다. 실패하면 `{ok: false, error}`만 돌려준다.
    #[func]
    fn build(name: GString) -> VarDictionary {
        match build_course(&name.to_string()) {
            Ok(course) => course_dict(&course),
            Err(error) => failure_dict(&error),
        }
    }

    /// 지정한 지역 보정 폴더로 지도 코스를 만든다. 격리된 시험·개발 자료를 확인할 때 쓴다.
    #[func]
    fn build_with_patch_dir(name: GString, patch_dir: GString) -> VarDictionary {
        let patch_dir = resolve_user_path(&patch_dir.to_string());
        match build_course_with_patch_dir(&name.to_string(), &patch_dir) {
            Ok(course) => course_dict(&course),
            Err(error) => failure_dict(&error),
        }
    }

    /// 메뉴에 보일 지도 코스 목록 `[{label, course, saved}]`(계약 v1.2). 저장소 코스(`assets/maps`) 다음에
    /// 경로 선택 화면이 저장한 경로(`cache/routes`, 최근 순)가 온다. 파일 내용은 열 때 검사한다.
    #[func]
    fn course_files() -> VarArray {
        course_files::list_course_files(&repo_root())
            .into_iter()
            .map(|file| {
                vdict! {
                    "label" => file.label.as_str(),
                    "course" => file.course.as_str(),
                    "saved" => file.saved,
                }
                .to_variant()
            })
            .collect()
    }
}
