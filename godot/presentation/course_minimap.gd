extends Control
## 코스와 확정 경로를 그리는 오프라인 미니맵. 경로를 다시 탐색하지 않는다.

const LOCAL_SCALE := 0.6 # 픽셀/m. 긴 경로에서도 근처 도로를 알아볼 수 있게 한다.
const ROUTE_COLOR := Color("58c4ef")

@export var heading_up := false:
	set(value):
		heading_up = value
		queue_redraw()
var overview := false

var lines: Array[PackedVector2Array] = []
## 선마다 한 번 계산해 둔 지면 좌표 범위. 화면 밖 선을 그리지 않는 데 쓴다.
var _line_bounds: Array[Rect2] = []
## 배경과 도로선만 그리는 뒤쪽 판. 배율·중심·회전·크기가 바뀔 때만 다시 그린다.
var _roads := Control.new()
## 뒤쪽 판을 마지막으로 그린 배율·중심·회전·크기.
var _roads_key := []
var route_points := PackedVector2Array()
var route_distances := PackedFloat32Array()
var progress_m := 0.0
var progress_segment := 0
var progress_fraction := 0.0
var cross_track_m := INF
var goal_progress_m := 0.0
var bounds := Rect2(Vector2(-10, -10), Vector2(20, 20))
var vehicle_position := Vector2.ZERO
var heading := 0.0
var goal := Vector2.ZERO
var has_goal := false


## 마우스 입력은 상위 버튼에 맡기고 크기가 달라지면 다시 그린다.
func _ready() -> void:
	mouse_filter = Control.MOUSE_FILTER_IGNORE
	clip_contents = true
	resized.connect(queue_redraw)
	_roads.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_roads.show_behind_parent = true
	_roads.set_anchors_preset(Control.PRESET_FULL_RECT)
	_roads.draw.connect(_draw_roads)
	add_child(_roads)


## 도로 띠·교차로·사각 노면에서 표시 선을 한 번 추출한다.
func configure(data: Dictionary) -> void:
	lines.clear()
	for strip in data.get("strips", []):
		if strip.get("kind", "road") != "road":
			continue
		for side in ["left", "right"]:
			var line := PackedVector2Array()
			for point: Vector3 in strip[side]:
				line.append(Vector2(point.x, point.z))
			if line.size() > 1:
				lines.append(line)
	for area in data.get("areas", []):
		var line := PackedVector2Array()
		for point: Vector3 in area.boundary:
			line.append(Vector2(point.x, point.z))
		if line.size() > 2:
			line.append(line[0])
			lines.append(line)
	for rect in data.get("surfaces", []):
		var line := PackedVector2Array()
		var center: Vector3 = rect.center
		var half: Vector2 = rect.size * 0.5
		for corner in [Vector2(-half.x, -half.y), Vector2(half.x, -half.y), Vector2(half.x, half.y), Vector2(-half.x, half.y), Vector2(-half.x, -half.y)]:
			line.append(Vector2(center.x, center.z) + corner.rotated(-float(rect.heading_rad)))
		lines.append(line)
	var start: Vector3 = data.get("start", {}).get("position", Vector3.ZERO)
	vehicle_position = Vector2(start.x, start.z)
	heading = data.get("start", {}).get("heading_rad", 0.0)
	var route: Dictionary = data.get("route", {})
	route_points.clear()
	for point: Vector3 in route.get("points", PackedVector3Array()):
		route_points.append(Vector2(point.x, point.z))
	route_distances = route.get("distances_m", PackedFloat32Array())
	if route_distances.size() != route_points.size():
		route_points.clear()
		route_distances.clear()
	progress_m = 0.0
	_update_progress()
	bounds = Rect2(vehicle_position, Vector2.ZERO)
	_line_bounds.clear()
	for line in lines:
		var box := Rect2(line[0], Vector2.ZERO)
		for point in line:
			box = box.expand(point)
		_line_bounds.append(box)
		bounds = bounds.merge(box)
	var target: Dictionary = data.get("goal", {})
	has_goal = not target.is_empty()
	if has_goal:
		var point: Vector3 = target.position
		goal = Vector2(point.x, point.z)
		bounds = bounds.expand(goal)
	goal_progress_m = 0.0
	if has_goal and route_points.size() > 1:
		var projection := _project_route(goal, route_distances[-1])
		goal_progress_m = _projected_distance(projection)
	bounds = bounds.grow(3.0)
	_roads_key = []
	queue_redraw()


## 실제 차량 자세가 달라질 때만 표시를 갱신한다.
func update_vehicle(position_3d: Vector3, heading_rad: float) -> void:
	var point := Vector2(position_3d.x, position_3d.z)
	if point != vehicle_position or heading_rad != heading:
		var moved := point != vehicle_position
		vehicle_position = point
		heading = heading_rad
		if moved:
			_update_progress()
		queue_redraw()


## 차량과 가장 가까운 경로 선분에 투영한다. 같은 위치를 재방문하면 이전 진행 거리와 가까운 쪽을 택한다.
func _update_progress() -> void:
	var projection := _project_route(vehicle_position, progress_m)
	progress_segment = int(projection.x)
	progress_fraction = projection.y
	cross_track_m = sqrt(projection.z)
	progress_m = _projected_distance(projection)


## 선분 번호, 선분 내 비율, 거리의 제곱을 반환한다. 동점이면 기준 누적 거리에 가까운 선분을 선택한다.
func _project_route(point: Vector2, reference_m: float) -> Vector3:
	var best := Vector3(0.0, 0.0, INF)
	for i in range(route_points.size() - 1):
		var start := route_points[i]
		var delta := route_points[i + 1] - start
		var length_squared := delta.length_squared()
		if length_squared == 0.0:
			continue
		var fraction := clampf((point - start).dot(delta) / length_squared, 0.0, 1.0)
		var error := point.distance_squared_to(start + delta * fraction)
		var candidate := Vector3(i, fraction, error)
		if is_equal_approx(error, best.z):
			if absf(_projected_distance(candidate) - reference_m) >= absf(_projected_distance(best) - reference_m):
				continue
		elif error >= best.z:
			continue
		best = candidate
	return best


## 선분 투영 결과를 경로 시작부터의 누적 거리로 환산한다.
func _projected_distance(projection: Vector3) -> float:
	var segment := int(projection.x)
	if segment + 1 >= route_distances.size():
		return 0.0
	return lerpf(route_distances[segment], route_distances[segment + 1], projection.y)


## 지도의 실제 표시 영역과 전체 코스에 맞는 배율을 사용한다.
func _fit_scale() -> float:
	var usable := (size - Vector2(24, 32)).max(Vector2.ONE)
	return minf(usable.x / maxf(bounds.size.x, 1.0), usable.y / maxf(bounds.size.y, 1.0))


## 긴 지정 경로 또는 진행 방향 모드에서는 차량 주변을 보여준다. 큰 지도는 전체 코스를 유지한다.
func _follows_vehicle(fit: float) -> bool:
	return not overview and (heading_up or (route_points.size() > 1 and fit < LOCAL_SCALE))


## 지면 좌표를 동일한 배율과 회전으로 미니맵의 화면 좌표로 바꾼다.
func map_point(point: Vector2) -> Vector2:
	var fit := _fit_scale()
	var follow := _follows_vehicle(fit)
	return _to_screen(point, follow, fit)


## 계산한 지도 모드와 배율을 여러 정점에 재사용한다.
func _to_screen(point: Vector2, follow: bool, fit: float) -> Vector2:
	var offset := point - (vehicle_position if follow else bounds.get_center())
	if follow and heading_up:
		offset = offset.rotated(heading)
	return offset * (LOCAL_SCALE if follow else fit) + size * 0.5 + Vector2(0, 6)


## 지도 밖 목표를 향하는 방향을 유지하면서 화살표를 패널 안쪽 테두리에 둔다.
func _goal_arrow_position(target: Vector2) -> Vector2:
	var frame := Rect2(Vector2(11, 26), (size - Vector2(22, 37)).max(Vector2.ONE))
	var center := frame.get_center()
	var delta := target - center
	var extent := frame.size * 0.5
	return center + delta / maxf(absf(delta.x) / extent.x, absf(delta.y) / extent.y)


## 도로 윤곽, 목표와 진행 방향 화살표를 그린다. 배경 지도 타일은 사용하지 않는다.
func _draw() -> void:
	var fit := _fit_scale()
	var follow := _follows_vehicle(fit)
	# 차가 움직여도 배율·중심·회전이 그대로면(전체 보기) 도로선은 다시 그리지 않는다.
	var key := [LOCAL_SCALE if follow else fit, vehicle_position if follow else bounds.get_center(), heading if follow and heading_up else 0.0, size]
	if key != _roads_key:
		_roads_key = key
		_roads.queue_redraw()
	_draw_route(follow, fit)
	if has_goal:
		var target := _to_screen(goal, follow, fit)
		var visible_area := Rect2(Vector2(7, 22), (size - Vector2(14, 29)).max(Vector2.ONE))
		if visible_area.has_point(target):
			draw_circle(target, 4.0, Color("f5cf7b"))
		else:
			var edge := _goal_arrow_position(target)
			_draw_arrow(edge, (target - edge).angle() + PI * 0.5, Color("f5cf7b"))
	var point := map_point(vehicle_position).clamp(Vector2(10, 24), size - Vector2(10, 10))
	var rotated := follow and heading_up
	_draw_arrow(point, 0.0 if rotated else -heading, Color("72e5ce"))
	var title := "코스 · 진행 ↑" if rotated else "코스 · 북 ↑"
	draw_string(ThemeDB.fallback_font, Vector2(8, 15), title, HORIZONTAL_ALIGNMENT_LEFT, -1, 10, Color("adc1d0"))


## 배경과 도로선을 뒤쪽 판에 그린다. 점마다 좌표를 바꾸지 않고 변환 행렬로 옮기며, 화면 밖 선은 건너뛴다.
func _draw_roads() -> void:
	_roads.draw_style_box(_background(), Rect2(Vector2.ZERO, size))
	if _roads_key.is_empty():
		return
	var zoom: float = _roads_key[0]
	var origin: Vector2 = _roads_key[1]
	var angle: float = _roads_key[2]
	var reach := size.length() * 0.5 / zoom + 8.0
	var view := Rect2(origin - Vector2(reach, reach), Vector2(reach, reach) * 2.0)
	_roads.draw_set_transform_matrix(Transform2D(angle, Vector2(zoom, zoom), 0.0, size * 0.5 + Vector2(0, 6)) * Transform2D(0.0, -origin))
	for i in lines.size():
		if _line_bounds[i].intersects(view, true):
			_roads.draw_polyline(lines[i], Color("8aa5b8"), 1.5 / zoom, true)
	_roads.draw_set_transform_matrix(Transform2D.IDENTITY)


## 투영한 곳에서 경로를 나누어 지나온 선과 남은 선을 다른 색으로 그린다.
func _draw_route(follow: bool, fit: float) -> void:
	if route_points.size() < 2:
		return
	var passed := PackedVector2Array()
	var remaining := PackedVector2Array()
	for i in range(route_points.size()):
		var point := _to_screen(route_points[i], follow, fit)
		if i <= progress_segment:
			passed.append(point)
		else:
			remaining.append(point)
	var split := passed[-1].lerp(remaining[0], progress_fraction)
	passed.append(split)
	remaining.insert(0, split)
	draw_polyline(passed, ROUTE_COLOR.darkened(0.55), 2.0, true)
	draw_polyline(remaining, ROUTE_COLOR, 2.5, true)


## 위쪽을 향하는 공통 화살표를 주어진 각도로 회전해 그린다.
func _draw_arrow(point: Vector2, angle: float, color: Color) -> void:
	var arrow := PackedVector2Array()
	for vertex in [Vector2(0, -7), Vector2(5, 5), Vector2(0, 2), Vector2(-5, 5)]:
		arrow.append(point + vertex.rotated(angle))
	draw_colored_polygon(arrow, color)


## 미니맵 바탕에만 쓰는 작은 반투명 패널 스타일을 만든다.
func _background() -> StyleBoxFlat:
	var style := StyleBoxFlat.new()
	style.bg_color = Color("0c1722")
	style.set_corner_radius_all(8)
	return style
