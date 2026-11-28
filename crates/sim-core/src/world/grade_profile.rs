//! 저장 경로의 주행 경사 측정(경사 보정 1단계, `PLAN-terrain-layers.md` B-1).
//!
//! 주행 동작은 바꾸지 않는다. 같은 원본 표고 격자에서 다음 방식의 경사를 경로 1 m 간격으로 계산해 비교한다.
//!
//! - 원본 격자: 평활화 없는 쌍선형 보간, 6 m 차분.
//! - 현재 방식: 주행과 같은 3×3 가중 평활화 격자, 6 m 차분(`RoadElevation::grade`).
//! - 평활화 W m: 현재 방식의 중심선 높이를 경로 길이 기준 W m 이동 평균으로 매끄럽게 한 뒤 중앙 차분.
//! - 횡방향 중앙값 + 평활화 W m: 도로 폭 방향 5점 높이의 중앙값을 W m 이동 평균한 뒤 중앙 차분.
//!
//! 이동 평균은 양 끝에서 창을 잘라 쓰므로 끝점 높이가 보존되지 않을 수 있다. 끝점 변화량을 함께 기록한다.
//! 원인 구분용으로 격자 칸 경계 근처 비율과 도로 폭 방향 높이 차(표면 고도 영향 지표)를 함께 낸다.
//! 실제 도로 경사와의 차이는 실측 자료가 없어 이 측정으로 판단할 수 없다.

use std::path::Path;

use glam::Vec2;

use super::elevation::RoadElevation;
use super::elevation_tiles;
use super::route_evaluation::RouteDriveEvaluator;

/// 측정 표본 간격(m).
pub const SAMPLE_STEP_M: f32 = 1.0;
/// 임시 경사 상한(15%).
pub const GRADE_LIMIT: f32 = 0.15;
/// 칸 경계 근처로 보는 거리(m). 현재 방식 6 m 차분의 절반이다.
pub const BOUNDARY_ZONE_M: f32 = 3.0;
/// 표면 고도 영향으로 보는 도로 폭 방향 높이 차(m, 임시값).
pub const SPREAD_SUSPECT_M: f32 = 2.0;
/// 비교할 이동 평균 창 길이(m).
pub const SMOOTH_WINDOWS_M: [f32; 2] = [30.0, 60.0];

/// 경로 중심선 위 표본 한 점.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathSample {
    /// 경로 시작부터의 거리(m).
    pub s_m: f32,
    /// 지역 좌표(x, z).
    pub point: Vec2,
    /// 진행 방향 단위 벡터.
    pub tangent: Vec2,
}

/// 한 방식의 경사 통계. 경사는 비율(0.15 = 15%)이다.
#[derive(Debug, Clone, PartialEq)]
pub struct VariantStats {
    /// 방식 이름.
    pub name: String,
    /// 최대 |경사|.
    pub max_abs: f32,
    /// 최대 |경사|가 나온 경로 거리(m).
    pub max_at_s_m: f32,
    /// 상위 1% |경사|(거리 기준 99번째 백분위).
    pub p99_abs: f32,
    /// |경사|가 상한을 넘는 거리 비율(0~1).
    pub over_limit_ratio: f32,
    /// 전체 평균 경사 (끝 높이 − 시작 높이) ÷ 길이.
    pub mean_grade: f32,
    /// 현재 방식 중심선 대비 시작 높이 변화(m).
    pub start_shift_m: f32,
    /// 현재 방식 중심선 대비 끝 높이 변화(m).
    pub end_shift_m: f32,
}

/// 원인 구분용 진단값.
#[derive(Debug, Clone, PartialEq)]
pub struct Diagnostics {
    /// 경로 중 칸 경계 근처 거리 비율(0~1).
    pub boundary_share: f32,
    /// 현재 방식 상한 초과 거리 중 칸 경계 근처 비율(0~1). 상한 초과가 없으면 `None`.
    pub boundary_share_of_over: Option<f32>,
    /// 칸 경계를 지나는 횟수.
    pub boundary_crossings: usize,
    /// 칸 경계 앞뒤 3 m의 현재 방식 경사 변화 최대값.
    pub boundary_jump_max: f32,
    /// 칸 경계 앞뒤 3 m의 현재 방식 경사 변화 평균값.
    pub boundary_jump_mean: f32,
    /// 도로 폭 방향 높이 차(최대 − 최소, m)의 중앙값.
    pub spread_p50_m: f32,
    /// 도로 폭 방향 높이 차의 99번째 백분위(m).
    pub spread_p99_m: f32,
    /// 도로 폭 방향 높이 차의 최대값(m).
    pub spread_max_m: f32,
    /// 현재 방식 상한 초과 거리 중 높이 차가 [`SPREAD_SUSPECT_M`] 이상인 비율. 상한 초과가 없으면 `None`.
    pub spread_suspect_share_of_over: Option<f32>,
}

/// 저장 경로 하나의 측정 결과.
#[derive(Debug, Clone)]
pub struct RouteGradeReport {
    /// 경로 길이(m).
    pub length_m: f32,
    /// 도로 폭(m).
    pub width_m: f32,
    /// 현재 방식 중심선의 (최저, 최고) 높이(m, 격자 최저점 기준).
    pub height_range_m: (f32, f32),
    /// 방식별 통계.
    pub variants: Vec<VariantStats>,
    /// 원인 구분용 진단값.
    pub diagnostics: Diagnostics,
    /// 표본별 값(CSV 출력용). 열 이름은 [`CSV_HEADER`].
    pub rows: Vec<Vec<f32>>,
}

/// 표본별 CSV 열 이름.
pub const CSV_HEADER: &str = "s_m,x_m,z_m,h_raw_m,h_current_m,h_lateral_m,spread_m,near_boundary,g_raw,g_current,g_smooth30,g_smooth60,g_lateral30,g_lateral60";

/// 안내선을 경로 길이 `step_m` 간격으로 다시 표본화한다. 마지막 점은 항상 포함한다.
pub fn resample(guide: &[Vec2], step_m: f32) -> Vec<PathSample> {
    let mut samples = Vec::new();
    let mut travelled = 0.0;
    let mut next = 0.0;
    for pair in guide.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let length = a.distance(b);
        if length < 1e-4 {
            continue;
        }
        let tangent = (b - a) / length;
        while next <= travelled + length {
            samples.push(PathSample {
                s_m: next,
                point: a + tangent * (next - travelled),
                tangent,
            });
            next += step_m;
        }
        travelled += length;
    }
    if let Some(last) = samples.last().copied()
        && travelled - last.s_m > 1e-3
        && let Some(&end) = guide.last()
    {
        samples.push(PathSample {
            s_m: travelled,
            point: end,
            tangent: last.tangent,
        });
    }
    samples
}

/// 각 표본의 중심선 높이.
pub fn centerline_heights(elevation: &RoadElevation, samples: &[PathSample]) -> Vec<f32> {
    samples.iter().map(|s| elevation.height(s.point)).collect()
}

/// 각 표본에서 진행 방향 ±3 m 차분 경사(`RoadElevation::grade`와 같은 식).
pub fn chord_grades(elevation: &RoadElevation, samples: &[PathSample]) -> Vec<f32> {
    samples
        .iter()
        .map(|s| elevation.grade(s.point, s.tangent))
        .collect()
}

/// 도로 폭 방향 5점(−w/2, −w/4, 0, w/4, w/2) 높이의 (중앙값, 최대 − 최소)를 표본마다 계산한다.
pub fn lateral_heights(
    elevation: &RoadElevation,
    samples: &[PathSample],
    width_m: f32,
) -> (Vec<f32>, Vec<f32>) {
    samples
        .iter()
        .map(|s| {
            let normal = Vec2::new(-s.tangent.y, s.tangent.x);
            let mut heights: Vec<f32> = (0..5)
                .map(|k| {
                    let offset = -width_m / 2.0 + width_m / 4.0 * k as f32;
                    elevation.height(s.point + normal * offset)
                })
                .collect();
            heights.sort_by(f32::total_cmp);
            (heights[2], heights[4] - heights[0])
        })
        .unzip()
}

/// 경로 길이 기준 이동 평균. 창 길이 `window_m`, 양 끝에서는 창을 경로 안으로 잘라 쓴다(끝점 높이가 바뀔 수 있음).
pub fn moving_average(heights: &[f32], step_m: f32, window_m: f32) -> Vec<f32> {
    let half = ((window_m / 2.0) / step_m).round() as usize;
    (0..heights.len())
        .map(|i| {
            let lo = i.saturating_sub(half);
            let hi = (i + half).min(heights.len() - 1);
            heights[lo..=hi].iter().sum::<f32>() / (hi - lo + 1) as f32
        })
        .collect()
}

/// 높이 열의 중앙 차분 경사. 양 끝은 한쪽 차분이다.
pub fn difference_grades(heights: &[f32], step_m: f32) -> Vec<f32> {
    let n = heights.len();
    (0..n)
        .map(|i| {
            if n < 2 {
                return 0.0;
            }
            let lo = i.saturating_sub(1);
            let hi = (i + 1).min(n - 1);
            (heights[hi] - heights[lo]) / (step_m * (hi - lo) as f32)
        })
        .collect()
}

/// 값의 `q`(0~1) 백분위. 비어 있으면 0.
pub fn quantile(values: &[f32], q: f32) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f32::total_cmp);
    let index = ((q * sorted.len() as f32).ceil() as usize).clamp(1, sorted.len()) - 1;
    sorted[index]
}

/// 한 방식의 경사·높이 열로 통계를 만든다. `reference`는 끝점 변화 비교 기준(현재 방식 중심선 높이)이다.
pub fn variant_stats(
    name: &str,
    samples: &[PathSample],
    grades: &[f32],
    heights: &[f32],
    reference: &[f32],
) -> VariantStats {
    let abs: Vec<f32> = grades.iter().map(|g| g.abs()).collect();
    let (max_index, max_abs) = abs
        .iter()
        .copied()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap_or((0, 0.0));
    let over = abs.iter().filter(|g| **g > GRADE_LIMIT).count();
    let length = samples.last().map_or(0.0, |s| s.s_m);
    let (first, last) = (heights.first(), heights.last());
    VariantStats {
        name: name.to_owned(),
        max_abs,
        max_at_s_m: samples.get(max_index).map_or(0.0, |s| s.s_m),
        p99_abs: quantile(&abs, 0.99),
        over_limit_ratio: if abs.is_empty() {
            0.0
        } else {
            over as f32 / abs.len() as f32
        },
        mean_grade: match (first, last) {
            (Some(a), Some(b)) if length > 0.0 => (b - a) / length,
            _ => 0.0,
        },
        start_shift_m: first.zip(reference.first()).map_or(0.0, |(a, b)| a - b),
        end_shift_m: last.zip(reference.last()).map_or(0.0, |(a, b)| a - b),
    }
}

/// 표본이 격자 칸 경계에서 `zone_m` 안에 있는지와, 앞 표본과 다른 칸인지(경계 통과)를 계산한다.
pub fn boundary_flags(
    elevation: &RoadElevation,
    samples: &[PathSample],
    zone_m: f32,
) -> (Vec<bool>, Vec<bool>) {
    let spacing = elevation.cell_coords(Vec2::ZERO) - elevation.cell_coords(Vec2::ONE);
    let cell_size = Vec2::new(1.0 / spacing.x.abs(), 1.0 / spacing.y.abs());
    let cells: Vec<Vec2> = samples
        .iter()
        .map(|s| elevation.cell_coords(s.point))
        .collect();
    let near = cells
        .iter()
        .map(|c| {
            let fx = c.x - c.x.floor();
            let fy = c.y - c.y.floor();
            fx.min(1.0 - fx) * cell_size.x < zone_m || fy.min(1.0 - fy) * cell_size.y < zone_m
        })
        .collect();
    let crossed = cells
        .iter()
        .enumerate()
        .map(|(i, c)| i > 0 && c.floor() != cells[i - 1].floor())
        .collect();
    (near, crossed)
}

/// 원본 격자 `raw`와 주행용 격자 `current`로 경로 하나의 경사를 측정한다.
pub fn measure(
    raw: &RoadElevation,
    current: &RoadElevation,
    guide: &[Vec2],
    width_m: f32,
) -> Result<RouteGradeReport, String> {
    let samples = resample(guide, SAMPLE_STEP_M);
    if samples.len() < 2 {
        return Err("route guide is too short to measure".into());
    }
    let raw_heights = centerline_heights(raw, &samples);
    let heights = centerline_heights(current, &samples);
    let (lateral, spread) = lateral_heights(current, &samples, width_m);
    let raw_grades = chord_grades(raw, &samples);
    let current_grades = chord_grades(current, &samples);

    let mut variants = vec![
        variant_stats("원본 격자", &samples, &raw_grades, &raw_heights, &heights),
        variant_stats("현재 방식", &samples, &current_grades, &heights, &heights),
    ];
    let mut columns = Vec::new();
    for (label, source) in [("평활화", &heights), ("횡방향 중앙값+평활화", &lateral)] {
        for window in SMOOTH_WINDOWS_M {
            let smooth = moving_average(source, SAMPLE_STEP_M, window);
            let grades = difference_grades(&smooth, SAMPLE_STEP_M);
            variants.push(variant_stats(
                &format!("{label} {window:.0} m"),
                &samples,
                &grades,
                &smooth,
                &heights,
            ));
            columns.push(grades);
        }
    }

    let (near, crossed) = boundary_flags(current, &samples, BOUNDARY_ZONE_M);
    let over: Vec<usize> = (0..samples.len())
        .filter(|&i| current_grades[i].abs() > GRADE_LIMIT)
        .collect();
    let share_of_over = |flag: &dyn Fn(usize) -> bool| {
        (!over.is_empty())
            .then(|| over.iter().filter(|&&i| flag(i)).count() as f32 / over.len() as f32)
    };
    let jumps: Vec<f32> = (0..samples.len())
        .filter(|&i| crossed[i])
        .map(|i| {
            let lo = i.saturating_sub(3);
            let hi = (i + 3).min(samples.len() - 1);
            (current_grades[hi] - current_grades[lo]).abs()
        })
        .collect();
    let diagnostics = Diagnostics {
        boundary_share: near.iter().filter(|n| **n).count() as f32 / near.len() as f32,
        boundary_share_of_over: share_of_over(&|i| near[i]),
        boundary_crossings: jumps.len(),
        boundary_jump_max: jumps.iter().copied().fold(0.0, f32::max),
        boundary_jump_mean: if jumps.is_empty() {
            0.0
        } else {
            jumps.iter().sum::<f32>() / jumps.len() as f32
        },
        spread_p50_m: quantile(&spread, 0.5),
        spread_p99_m: quantile(&spread, 0.99),
        spread_max_m: spread.iter().copied().fold(0.0, f32::max),
        spread_suspect_share_of_over: share_of_over(&|i| spread[i] >= SPREAD_SUSPECT_M),
    };

    let rows = (0..samples.len())
        .map(|i| {
            let s = samples[i];
            vec![
                s.s_m,
                s.point.x,
                s.point.y,
                raw_heights[i],
                heights[i],
                lateral[i],
                spread[i],
                f32::from(u8::from(near[i])),
                raw_grades[i],
                current_grades[i],
                columns[0][i],
                columns[1][i],
                columns[2][i],
                columns[3][i],
            ]
        })
        .collect();
    let height_range_m = heights
        .iter()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &h| {
            (lo.min(h), hi.max(h))
        });
    Ok(RouteGradeReport {
        length_m: samples.last().map_or(0.0, |s| s.s_m),
        width_m,
        height_range_m,
        variants,
        diagnostics,
        rows,
    })
}

/// 저장 경로 파일을 읽어 고도 캐시 `cache`의 원본 격자로 경사를 측정한다. 캐시에 없는 타일은 `fetch`로 받는다.
pub fn measure_route_file(
    path: &Path,
    cache: &Path,
    fetch: impl FnMut(&str) -> Result<Vec<u8>, String>,
) -> Result<RouteGradeReport, String> {
    let evaluator = RouteDriveEvaluator::load_map_file(path)?;
    let origin = evaluator
        .elevation_origin()
        .ok_or("route does not request elevation or is not ground-only")?;
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let table: toml::Table = toml::from_str(&text).map_err(|e| e.to_string())?;
    let width_m = table
        .get("width_m")
        .and_then(|value| value.as_float().or(value.as_integer().map(|v| v as f64)))
        .unwrap_or(6.0) as f32;
    let grid = elevation_tiles::load_grid_with(cache, origin, evaluator.guide(), fetch)?;
    let raw = RoadElevation::from_grid_with(grid.clone(), false)?;
    let current = RoadElevation::from_grid(grid)?;
    measure(&raw, &current, evaluator.guide(), width_m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::elevation::ElevationFile;

    /// 위도 34°에서 경도 방향으로 일정하게 오르는 격자(칸마다 `rise_m`)를 만든다.
    fn ramp(rise_m: f32) -> ElevationFile {
        ElevationFile {
            origin: [34.0, 128.0],
            north_west: [34.0 + 5.0 / 3600.0, 128.0 - 5.0 / 3600.0],
            samples_m: (0..12)
                .map(|_| (0..12).map(|col| 100.0 + rise_m * col as f32).collect())
                .collect(),
        }
    }

    #[test]
    fn resample_keeps_spacing_and_end() {
        let guide = [Vec2::ZERO, Vec2::new(10.5, 0.0)];
        let samples = resample(&guide, 1.0);
        assert_eq!(samples.len(), 12);
        assert_eq!(samples[3].s_m, 3.0);
        assert_eq!(samples.last().unwrap().point, Vec2::new(10.5, 0.0));
    }

    #[test]
    fn moving_average_keeps_linear_ramp_inside_and_shifts_ends_only_when_curved() {
        let linear: Vec<f32> = (0..50).map(|i| i as f32 * 0.1).collect();
        let smooth = moving_average(&linear, 1.0, 10.0);
        assert!((smooth[25] - linear[25]).abs() < 1e-4);
        assert!(
            (smooth[0] - linear[0]).abs() > 0.1,
            "edge window moves the end"
        );
        let flat = vec![3.0; 20];
        assert_eq!(moving_average(&flat, 1.0, 30.0), flat);
    }

    #[test]
    fn difference_grades_match_constant_slope() {
        let heights: Vec<f32> = (0..10).map(|i| i as f32 * 0.08).collect();
        assert!(
            difference_grades(&heights, 1.0)
                .iter()
                .all(|g| (g - 0.08).abs() < 1e-5)
        );
    }

    #[test]
    fn quantile_uses_upper_rank() {
        let values: Vec<f32> = (1..=100).map(|v| v as f32).collect();
        assert_eq!(quantile(&values, 0.99), 99.0);
        assert_eq!(quantile(&values, 0.5), 50.0);
        assert_eq!(quantile(&[], 0.99), 0.0);
    }

    /// 일정한 오르막: 모든 방식의 최대 경사는 같고, 이동 평균은 끝점 높이를 당겨 평균 경사를 줄인다.
    #[test]
    fn uniform_ramp_keeps_max_grade_but_smoothing_moves_ends() {
        let grid = ramp(2.0);
        let raw = RoadElevation::from_grid_with(grid.clone(), false).unwrap();
        let current = RoadElevation::from_grid(grid).unwrap();
        let cell = raw.cell_coords(Vec2::ZERO) - raw.cell_coords(Vec2::X);
        let expected = 2.0 * cell.x.abs();
        let guide = [Vec2::new(-80.0, 20.0), Vec2::new(80.0, 20.0)];
        let report = measure(&raw, &current, &guide, 6.0).unwrap();
        for variant in &report.variants {
            assert!(
                (variant.max_abs - expected).abs() < 0.01,
                "{}: max {} vs {expected}",
                variant.name,
                variant.max_abs
            );
            let smoothed = variant.name.contains("평활화");
            let keeps_mean = (variant.mean_grade.abs() - expected).abs() < 0.005;
            assert_eq!(
                keeps_mean, !smoothed,
                "{}: mean {}",
                variant.name, variant.mean_grade
            );
            assert_eq!(
                variant.start_shift_m.abs() > 0.5,
                smoothed,
                "{}",
                variant.name
            );
        }
        assert!(
            report.diagnostics.spread_max_m < 0.01,
            "flat across the road"
        );
        assert!(report.diagnostics.boundary_crossings > 0);
    }

    #[test]
    fn step_in_grid_shows_as_boundary_spike_that_smoothing_reduces() {
        let mut grid = ramp(0.0);
        for row in &mut grid.samples_m {
            for height in row.iter_mut().skip(6) {
                *height += 10.0;
            }
        }
        let raw = RoadElevation::from_grid_with(grid.clone(), false).unwrap();
        let current = RoadElevation::from_grid(grid).unwrap();
        let guide = [Vec2::new(-80.0, 20.0), Vec2::new(80.0, 20.0)];
        let report = measure(&raw, &current, &guide, 6.0).unwrap();
        let by_name = |name: &str| {
            report
                .variants
                .iter()
                .find(|v| v.name == name)
                .unwrap()
                .clone()
        };
        let now = by_name("현재 방식");
        let smooth = by_name("평활화 60 m");
        assert!(now.max_abs > GRADE_LIMIT);
        assert!(smooth.max_abs < now.max_abs);
        assert_eq!(report.rows[0].len(), CSV_HEADER.split(',').count());
    }
}
