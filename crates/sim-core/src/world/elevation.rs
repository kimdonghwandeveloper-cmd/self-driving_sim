//! 지상 코스의 DEM 표본을 지역 평면에서 보간한다.
use std::path::Path;

use glam::Vec2;
use serde::{Deserialize, Serialize};

use super::map::{LatLon, project};

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ElevationFile {
    pub origin: [f64; 2],
    pub north_west: [f64; 2],
    pub samples_m: Vec<Vec<f32>>,
}

/// 1초 간격 지형 고도 격자. 높이는 격자의 최저점 기준으로 반환한다.
///
/// 경로 코스는 [`RoadElevation::with_grade_cap`]으로 경로를 따라 경사 상한을 지키는 높이 보정을 더할 수 있다.
#[derive(Debug, Clone)]
pub struct RoadElevation {
    origin: LatLon,
    north_west: Vec2,
    spacing: Vec2,
    samples: Vec<Vec<f32>>,
    datum: f32,
    /// 경로를 따라 더하는 높이 보정. 없으면 지형 격자 그대로다.
    profile: Option<std::sync::Arc<RoadProfile>>,
}

/// 경사 상한(임시값, 15%). `PLAN-terrain-layers.md` B-1.
pub const GRADE_CAP: f32 = 0.15;
/// 프로파일을 맞출 때 쓰는 상한 비율. 주행 경사(6 m 차분)가 [`GRADE_CAP`]을 넘지 않도록 여유를 둔다(임시값).
const PROFILE_CAP_MARGIN: f32 = 0.95;
/// 경사 상한 전 높이를 경로 길이 기준으로 고르게 펴는 창 길이(m, 임시값).
const PROFILE_SMOOTH_M: f32 = 30.0;
/// 상한을 맞춘 뒤 꺾임을 둥글게 하는 창 길이(m, 임시값).
const PROFILE_ROUND_M: f32 = 12.0;
/// 경사를 맞추려고 지형 높이를 바꿀 수 있는 한도(m). 앞 값으로 안 되면 다음 값으로 늘린다(임시값).
const PROFILE_CHANGE_STEPS_M: [f32; 4] = [3.0, 6.0, 12.0, 1.0e4];
/// 보정 높이를 저장하는 경로 점 간격(m).
const PROFILE_STEP_M: f32 = 1.0;
/// 경로 중심에서 이 거리(m)까지는 보정 높이를 그대로 쓴다(노면·연석).
const PROFILE_FULL_M: f32 = 8.0;
/// 경로 중심에서 이 거리(m)에서 보정이 0이 된다(주변 지면으로 이어짐).
const PROFILE_FADE_M: f32 = 30.0;
/// 가까운 경로 점을 찾는 격자 칸 크기(m). [`PROFILE_FADE_M`]보다 커야 이웃 칸만 보면 된다.
const PROFILE_CELL_M: f32 = 32.0;

/// 경로를 따라 더하는 높이 보정. 경로 점 근처에서 그 점의 보정을 거리에 따라 줄여 쓴다.
#[derive(Debug)]
struct RoadProfile {
    /// 보정을 정한 경로 점([`PROFILE_STEP_M`] 간격).
    points: Vec<Vec2>,
    /// 각 점의 높이 보정(m).
    delta: Vec<f32>,
    /// 격자 칸별 경로 점 번호.
    cells: std::collections::HashMap<(i32, i32), Vec<usize>>,
}

impl RoadProfile {
    /// 점 `point`의 높이 보정을 구한다. 가장 가까운 경로 점의 보정을 거리에 따라 줄인다.
    fn correction(&self, point: Vec2) -> f32 {
        let cell = cell_of(point);
        let mut best: Option<(f32, usize)> = None;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for &i in self
                    .cells
                    .get(&(cell.0 + dx, cell.1 + dy))
                    .into_iter()
                    .flatten()
                {
                    let d = self.points[i].distance_squared(point);
                    if best.is_none_or(|(b, _)| d < b) {
                        best = Some((d, i));
                    }
                }
            }
        }
        let Some((_, i)) = best else {
            return 0.0;
        };
        // 가장 가까운 점 앞뒤 구간에 수선을 내려 보정을 선형 보간한다(계단 없이 이어지게).
        let mut nearest = (self.points[i].distance(point), self.delta[i]);
        for (a, b) in [
            (i.saturating_sub(1), i),
            (i, (i + 1).min(self.points.len() - 1)),
        ] {
            if a == b {
                continue;
            }
            let (pa, pb) = (self.points[a], self.points[b]);
            let t =
                ((point - pa).dot(pb - pa) / pa.distance_squared(pb).max(1.0e-6)).clamp(0.0, 1.0);
            let d = point.distance(pa.lerp(pb, t));
            if d < nearest.0 {
                nearest = (d, self.delta[a] + (self.delta[b] - self.delta[a]) * t);
            }
        }
        let (d, delta) = nearest;
        let weight = if d <= PROFILE_FULL_M {
            1.0
        } else {
            (1.0 - (d - PROFILE_FULL_M) / (PROFILE_FADE_M - PROFILE_FULL_M)).max(0.0)
        };
        delta * weight
    }
}

/// 1 m 간격 높이 열을 길이 `window_m` 창으로 고르게 편다. 양 끝에서는 창을 좌우 같은 폭으로 줄여 끝점 높이와
/// 직선 경사를 그대로 둔다.
fn symmetric_average(heights: &[f32], window_m: f32) -> Vec<f32> {
    let half = (window_m / 2.0).round() as usize;
    let n = heights.len();
    (0..n)
        .map(|i| {
            let k = half.min(i).min(n - 1 - i);
            heights[i - k..=i + k].iter().sum::<f32>() / (2 * k + 1) as f32
        })
        .collect()
}

/// 점이 속한 경로 점 찾기 격자 칸.
fn cell_of(point: Vec2) -> (i32, i32) {
    (
        (point.x / PROFILE_CELL_M).floor() as i32,
        (point.y / PROFILE_CELL_M).floor() as i32,
    )
}

/// 경사 상한 적용 결과(확인·안내용).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GradeCapReport {
    /// 보정 전 경로의 최대 경사(6 m 차분, 비율).
    pub max_grade_before: f32,
    /// 보정 뒤 경로의 최대 경사(6 m 차분, 비율).
    pub max_grade_after: f32,
    /// 지형 대비 가장 크게 바꾼 높이(m).
    pub max_change_m: f32,
}

impl RoadElevation {
    /// 코스와 같은 이름의 .elevation.toml이 있으면 읽어 검증한다.
    pub fn load_for_course(course_path: &Path) -> Result<Option<Self>, String> {
        let path = course_path.with_extension("elevation.toml");
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("{}: {error}", path.display())),
        };
        Self::parse(&text)
            .map(Some)
            .map_err(|error| format!("{}: {error}", path.display()))
    }

    /// 격자 원점과 유효한 고도 표본만 받아 지역 좌표로 변환한다.
    pub fn parse(text: &str) -> Result<Self, String> {
        let file = toml::from_str(text).map_err(|error| error.to_string())?;
        Self::from_grid(file)
    }

    /// 원본 표고 표본을 검증하고 주행용 격자를 구성한다.
    pub(crate) fn from_grid(file: ElevationFile) -> Result<Self, String> {
        Self::from_grid_with(file, true)
    }

    /// 원본 표고 표본을 검증하고, `smooth`이면 주행용 3×3 가중 평활화를 적용해 격자를 구성한다.
    /// 평활화를 끈 격자는 경사 측정(`grade_profile`)에서 원본 표고와 비교할 때만 쓴다.
    pub(crate) fn from_grid_with(file: ElevationFile, smooth: bool) -> Result<Self, String> {
        let [lat, lon] = file.origin;
        let [north, west] = file.north_west;
        let width = file.samples_m.first().map_or(0, Vec::len);
        if !(2..=512).contains(&file.samples_m.len())
            || !(2..=512).contains(&width)
            || !(-85.0..=85.0).contains(&lat)
            || !(-85.0..=85.0).contains(&north)
            || !(-180.0..=180.0).contains(&lon)
            || !(-180.0..=180.0).contains(&west)
            || file
                .samples_m
                .iter()
                .any(|row| row.len() != width || row.iter().any(|h| !(-500.0..=9000.0).contains(h)))
        {
            return Err("invalid 1-arcsecond road elevation grid".to_owned());
        }
        let origin = LatLon { lat, lon };
        let north_west = project(
            origin,
            LatLon {
                lat: north,
                lon: west,
            },
        );
        let spacing = project(
            origin,
            LatLon {
                lat: lat - 1.0 / 3600.0,
                lon: lon + 1.0 / 3600.0,
            },
        );
        // 원본 1 m 단위 계단을 완화하도록 가까운 표본에 더 큰 가중치를 준다.
        let source = file.samples_m;
        let mut samples = source.clone();
        let last_row = source.len() - 1;
        let last_col = width - 1;
        for (row_index, row) in samples.iter_mut().enumerate().filter(|_| smooth) {
            for (col_index, height) in row.iter_mut().enumerate() {
                let north = row_index.saturating_sub(1);
                let south = (row_index + 1).min(last_row);
                let west = col_index.saturating_sub(1);
                let east = (col_index + 1).min(last_col);
                *height = (source[row_index][col_index] * 4.0
                    + source[north][col_index]
                    + source[south][col_index]
                    + source[row_index][west]
                    + source[row_index][east])
                    / 8.0;
            }
        }
        let datum = samples
            .iter()
            .flatten()
            .copied()
            .fold(f32::INFINITY, f32::min);
        Ok(Self {
            origin,
            north_west,
            spacing,
            samples,
            datum,
            profile: None,
        })
    }

    /// 경로 `guide`를 따라 높이를 고르게 펴고 경사가 [`GRADE_CAP`]을 넘지 않게 보정한 높이를 더한다.
    ///
    /// 1 m 간격 지형 높이를 [`PROFILE_SMOOTH_M`] 창으로 편 뒤, 양 끝을 고정하고 이웃 경사를 상한 안에 두는
    /// 프로파일([`super::grade_profile::fit_capped_nearest`])을 지형 변경 한도를 늘려 가며 찾는다. 경로 전체 평균
    /// 경사가 상한보다 가파르면 그 평균 경사를 상한으로 쓴다. 꺾임은 [`PROFILE_ROUND_M`] 창으로 둥글게 한다.
    /// 노면(경로 중심 [`PROFILE_FULL_M`] 안)은 보정 높이를 그대로, 그 밖은 [`PROFILE_FADE_M`]까지 지형으로 잇는다.
    pub fn with_grade_cap(mut self, guide: &[Vec2]) -> (Self, GradeCapReport) {
        use super::grade_profile::{fit_capped_nearest, resample};
        self.profile = None;
        let samples = resample(guide, 1.0);
        let unchanged = |this: Self| {
            let grade = this.max_route_grade(guide);
            let report = GradeCapReport {
                max_grade_before: grade,
                max_grade_after: grade,
                max_change_m: 0.0,
            };
            (this, report)
        };
        if samples.len() < 3 {
            return unchanged(self);
        }
        let before = self.max_route_grade(guide);
        let s: Vec<f32> = samples.iter().map(|p| p.s_m).collect();
        let raw: Vec<f32> = samples.iter().map(|p| self.height(p.point)).collect();
        let smooth = symmetric_average(&raw, PROFILE_SMOOTH_M);
        let length = s[s.len() - 1].max(1.0);
        let average = (smooth[smooth.len() - 1] - smooth[0]).abs() / length;
        // 굽은 곳의 6 m 차분이 경로 점 사이 높이보다 조금 가파르게 재지는 몫을 남겨 둔다.
        let cap = (GRADE_CAP * PROFILE_CAP_MARGIN).max(average * 1.001);
        let Some(capped) = PROFILE_CHANGE_STEPS_M
            .iter()
            .find_map(|&change| fit_capped_nearest(&s, &smooth, cap, change))
        else {
            return unchanged(self);
        };
        // 꺾임을 둥글게 하되, 그 때문에 상한을 넘으면 둥글게 하기 전 프로파일을 쓴다.
        let rounded = symmetric_average(&capped, PROFILE_ROUND_M);
        let steepest = |p: &[f32]| {
            p.windows(2)
                .zip(s.windows(2))
                .map(|(h, x)| (h[1] - h[0]).abs() / (x[1] - x[0]).max(1.0e-6))
                .fold(0.0f32, f32::max)
        };
        let profile = if steepest(&rounded) <= cap * 1.001 {
            rounded
        } else {
            capped
        };
        let step = (PROFILE_STEP_M as usize).max(1);
        let mut points = Vec::new();
        let mut delta = Vec::new();
        let mut cells: std::collections::HashMap<(i32, i32), Vec<usize>> = Default::default();
        for i in (0..samples.len())
            .step_by(step)
            .chain(std::iter::once(samples.len() - 1))
        {
            if points.last() == Some(&samples[i].point) {
                continue;
            }
            cells
                .entry(cell_of(samples[i].point))
                .or_default()
                .push(points.len());
            points.push(samples[i].point);
            delta.push(profile[i] - raw[i]);
        }
        let max_change_m = delta.iter().fold(0.0f32, |m, d| m.max(d.abs()));
        self.profile = Some(std::sync::Arc::new(RoadProfile {
            points,
            delta,
            cells,
        }));
        let after = self.max_route_grade(guide);
        (
            self,
            GradeCapReport {
                max_grade_before: before,
                max_grade_after: after,
                max_change_m,
            },
        )
    }

    /// 경로를 1 m 간격으로 따라가며 [`Self::grade`]의 최대 절댓값을 구한다.
    pub fn max_route_grade(&self, guide: &[Vec2]) -> f32 {
        super::grade_profile::resample(guide, 1.0)
            .iter()
            .map(|p| self.grade(p.point, p.tangent).abs())
            .fold(0.0, f32::max)
    }

    /// 지역 좌표의 높이. 지형 격자 높이에 경로 높이 보정(있으면)을 더한다.
    pub fn height(&self, point: Vec2) -> f32 {
        self.terrain_height(point)
            + self
                .profile
                .as_ref()
                .map_or(0.0, |profile| profile.correction(point))
    }

    /// 주행 격자를 바꾸지 않고 동일한 원점·기준면으로 표시 전용 원경을 불러온다.
    pub fn far_terrain(&self, cache: &Path) -> Result<Self, String> {
        let last = Vec2::new(
            (self.samples[0].len() - 1) as f32,
            (self.samples.len() - 1) as f32,
        );
        let margin = Vec2::splat(3100.0);
        let bounds = [
            self.north_west - margin,
            self.north_west + last * self.spacing + margin,
        ];
        let mut far = super::elevation_tiles::load_profile(cache, self.origin, &bounds)?;
        far.datum = self.datum;
        Ok(far)
    }

    /// 지역 좌표의 지형 높이를 쌍선형으로 보간한다. 격자 밖에서는 가장 가까운 가장자리를 쓴다.
    pub fn terrain_height(&self, point: Vec2) -> f32 {
        let cell = (point - self.north_west) / self.spacing;
        let row = cell.y.clamp(0.0, (self.samples.len() - 1) as f32);
        let col = cell.x.clamp(0.0, (self.samples[0].len() - 1) as f32);
        let r = (row as usize).min(self.samples.len() - 2);
        let c = (col as usize).min(self.samples[0].len() - 2);
        let fraction = col - c as f32;
        let north = self.samples[r][c] * (1.0 - fraction) + self.samples[r][c + 1] * fraction;
        let south =
            self.samples[r + 1][c] * (1.0 - fraction) + self.samples[r + 1][c + 1] * fraction;
        north + (south - north) * (row - r as f32) - self.datum
    }

    /// 지역 좌표를 격자 칸 좌표(열, 행; 소수부는 칸 안 위치)로 바꾼다. 경사 측정에서 칸 경계를 찾을 때 쓴다.
    pub fn cell_coords(&self, point: Vec2) -> Vec2 {
        (point - self.north_west) / self.spacing
    }

    /// 주어진 방향의 높이 변화량을 6 m 구간에서 계산해 차량 경사로 사용한다.
    pub fn grade(&self, position: Vec2, direction: Vec2) -> f32 {
        let offset = direction * 3.0;
        (self.height(position + offset) - self.height(position - offset)) / 6.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 위도 34°의 12×12 격자. `height(col)`이 열마다의 높이다.
    fn grid(height: impl Fn(usize) -> f32) -> RoadElevation {
        RoadElevation::from_grid(ElevationFile {
            origin: [34.0, 128.0],
            north_west: [34.0 + 5.0 / 3600.0, 128.0 - 5.0 / 3600.0],
            samples_m: (0..12).map(|_| (0..12).map(&height).collect()).collect(),
        })
        .unwrap()
    }

    /// 동서로 가로지르는 직선 경로.
    fn east_route() -> Vec<Vec2> {
        vec![Vec2::new(-100.0, 20.0), Vec2::new(130.0, 20.0)]
    }

    /// 12 m 절벽을 가로지르는 경로의 경사가 상한 안으로 줄고, 경로에서 먼 지형은 그대로다.
    #[test]
    fn cliff_is_capped_along_route() {
        let terrain = grid(|col| if col < 6 { 100.0 } else { 112.0 });
        let route = east_route();
        let (capped, report) = terrain.clone().with_grade_cap(&route);
        assert!(report.max_grade_before > 0.3, "{report:?}");
        assert!(report.max_grade_after <= GRADE_CAP + 0.005, "{report:?}");
        assert!(
            report.max_change_m > 0.5 && report.max_change_m <= 6.0,
            "{report:?}"
        );
        assert!((capped.max_route_grade(&route) - report.max_grade_after).abs() < 1e-6);
        let far = Vec2::new(10.0, 20.0 + PROFILE_FADE_M + 5.0);
        assert!((capped.height(far) - terrain.height(far)).abs() < 1e-6);
    }

    /// 원경 표본에는 도로 경사 보정이 섞이지 않는다.
    #[test]
    fn terrain_samples_ignore_grade_cap() {
        let terrain = grid(|col| if col < 6 { 100.0 } else { 112.0 });
        let route = east_route();
        let (road, _) = terrain.clone().with_grade_cap(&route);
        for p in route {
            assert_eq!(road.terrain_height(p), terrain.height(p));
        }
    }

    /// 평지와 완만한 경사 경로는 높이가 바뀌지 않는다.
    #[test]
    fn gentle_terrain_is_unchanged() {
        for terrain in [grid(|_| 100.0), grid(|col| 100.0 + col as f32 * 1.0)] {
            let route = east_route();
            let (capped, report) = terrain.clone().with_grade_cap(&route);
            assert!(report.max_grade_before < GRADE_CAP, "{report:?}");
            assert!(report.max_change_m < 0.5, "{report:?}");
            let mid = Vec2::new(10.0, 20.0);
            assert!((capped.height(mid) - terrain.height(mid)).abs() < 0.5);
        }
    }
}
