extends MeshInstance3D
## 확정 경로 주변의 안내 띠와 회전 화살표만 그린다. 충돌 노드는 만들지 않는다.

const LOOK_AHEAD_M := 80.0
const UPDATE_STEP_M := 2.0
const HALF_WIDTH_M := 0.3
const ROAD_OFFSET_M := 0.02
const TURN_LEAD_M := 30.0
const MAX_EDGE_M := 2.0
const ROAD_Y := preload("res://presentation/course_mesh.gd").ROAD_SURFACE_OFFSET_M

var _points := PackedVector3Array()
var _distances := PackedFloat32Array()
var _turns: Array = []
var _height_at: Callable
var _last_bucket := -1


## 코스 자료를 보관하고 재사용할 안내 전용 재질을 만든다.
func configure(data: Dictionary, height_at: Callable) -> void:
	var route: Dictionary = data.get("route", {})
	_points = route.get("points", PackedVector3Array())
	_distances = route.get("distances_m", PackedFloat32Array())
	_turns = data.get("turns", [])
	_height_at = height_at
	_last_bucket = -1
	mesh = null
	var paint := StandardMaterial3D.new()
	paint.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	paint.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	paint.cull_mode = BaseMaterial3D.CULL_DISABLED
	paint.albedo_color = Color(0.11, 0.72, 1.0, 0.5)
	material_override = paint
	cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF


## 유효한 경로가 있을 때만 표시를 켤 수 있다.
func has_route() -> bool:
	return _points.size() >= 2 and _points.size() == _distances.size() and _distances[-1] > 0.0


## 2m 단위로 앞쪽 안내 메시를 갱신하고 같은 구간 안에서는 메시를 재사용한다.
func update_progress(progress_m: float) -> void:
	if not visible or not has_route():
		return
	var bucket := ceili(progress_m / UPDATE_STEP_M)
	if bucket == _last_bucket:
		return
	_last_bucket = bucket
	var first := bucket * UPDATE_STEP_M
	var last := minf(_distances[-1], first + LOOK_AHEAD_M - UPDATE_STEP_M)
	if last <= first:
		mesh = null
		return
	var vertices := PackedVector3Array()
	var line := PackedVector3Array([_point_at(first)])
	var i := _segment_at(first) + 1
	while i < _points.size() and _distances[i] < last:
		_append_samples(line, _points[i])
		i += 1
	_append_samples(line, _point_at(last))
	_append_ribbon(vertices, line)
	_append_turn(vertices, first, last)
	if vertices.is_empty():
		mesh = null
		return
	var arrays := []
	arrays.resize(Mesh.ARRAY_MAX)
	arrays[Mesh.ARRAY_VERTEX] = vertices
	var geometry := ArrayMesh.new()
	geometry.add_surface_from_arrays(Mesh.PRIMITIVE_TRIANGLES, arrays)
	mesh = geometry


## 누적 거리 배열에서 해당 위치를 포함하는 선분을 이진 탐색한다.
func _segment_at(distance: float) -> int:
	var low := 0
	var high := _distances.size() - 1
	while high - low > 1:
		var middle := (low + high) >> 1
		if _distances[middle] <= distance:
			low = middle
		else:
			high = middle
	return low


## 요청한 누적 거리의 경로 중심점을 보간한다.
func _point_at(distance: float) -> Vector3:
	var segment := _segment_at(distance)
	var length := _distances[segment + 1] - _distances[segment]
	var fraction := clampf((distance - _distances[segment]) / length, 0.0, 1.0) if length > 0.0 else 0.0
	return _points[segment].lerp(_points[segment + 1], fraction)


## 긴 직선도 추가 정점으로 나누어 경사면의 높이 변화를 따라가게 한다.
func _append_samples(line: PackedVector3Array, end: Vector3) -> void:
	var start := line[-1]
	var length := start.distance_to(end)
	var steps := ceili(length / MAX_EDGE_M)
	for j in range(1, steps + 1):
		line.append(start.lerp(end, float(j) / steps))


## 인접 선분의 공통 경계를 사용해 곡선에서 띠가 갈라지지 않게 만든다.
func _append_ribbon(vertices: PackedVector3Array, line: PackedVector3Array) -> void:
	var previous_left := Vector3.ZERO
	var previous_right := Vector3.ZERO
	for i in range(line.size()):
		var entry := (line[i] - line[maxi(0, i - 1)]).normalized()
		var exit := (line[mini(i + 1, line.size() - 1)] - line[i]).normalized()
		var side := (entry + exit).normalized().cross(Vector3.UP) * HALF_WIDTH_M
		var left := _raised(line[i] - side, ROAD_OFFSET_M)
		var right := _raised(line[i] + side, ROAD_OFFSET_M)
		if i > 0:
			vertices.append_array([previous_left, previous_right, left, previous_right, right, left])
		previous_left = left
		previous_right = right


## 다음 비직진 교차로 30m 전의 노면에 방향을 가리키는 삼각 화살표를 더한다.
func _append_turn(vertices: PackedVector3Array, first: float, last: float) -> void:
	for turn: Dictionary in _turns:
		# 회전교차로는 노면 띠가 원형 차로를 따라가므로 화살표를 따로 그리지 않는다.
		if turn.kind in ["straight", "roundabout"] or float(turn.distance_m) < first:
			continue
		var distance := float(turn.distance_m) - TURN_LEAD_M
		if distance < first or distance > last:
			return
		var center := _point_at(distance)
		var ahead := (_point_at(distance + 0.5) - _point_at(distance - 0.5)).normalized()
		var angles := {"left": PI * 0.25, "right": -PI * 0.25, "u_turn": PI}
		ahead = ahead.rotated(Vector3.UP, angles.get(turn.kind, 0.0))
		var side := ahead.cross(Vector3.UP) * 0.48
		for point in [center + ahead * 0.8, center - ahead * 0.35 + side, center - ahead * 0.35 - side]:
			vertices.append(_raised(point, ROAD_OFFSET_M + 0.005))
		return


## 도로 메시와 같은 지점의 고도를 사용하고 표시용 간격만 더한다.
func _raised(point: Vector3, offset: float) -> Vector3:
	var height := float(_height_at.call(point.x, point.z)) if _height_at.is_valid() else 0.0
	return Vector3(point.x, height + ROAD_Y + offset, point.z)
