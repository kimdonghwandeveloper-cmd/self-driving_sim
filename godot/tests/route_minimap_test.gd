extends SceneTree
## 경로 투영, 목표 화살표, 지도 방향과 자유 주행 초기화를 검증한다.

const MiniMap = preload("res://presentation/course_minimap.gd")
var failed := false


## 지도 노드가 준비된 뒤 화면 좌표와 진행 거리를 확인한다.
func _initialize() -> void:
	call_deferred("_run")


## 긴 경로와 자유 주행을 같은 미니맵에서 차례로 검사한다.
func _run() -> void:
	var map := MiniMap.new()
	root.add_child(map)
	map.size = Vector2(150, 108)
	map.configure({
		"route": {
			"points": PackedVector3Array([Vector3.ZERO, Vector3(200, 0, 0), Vector3(200, 0, -200)]),
			"distances_m": PackedFloat32Array([0, 200, 400]),
		},
		"goal": {"position": Vector3(200, 0, -200)},
	})
	map.update_vehicle(Vector3(80, 2, 3), -PI * 0.5)
	_check(is_equal_approx(map.progress_m, 80.0) and map.progress_segment == 0, "첫 구간 투영")
	var target := map.map_point(map.goal)
	_check(not Rect2(Vector2.ZERO, map.size).has_point(target), "긴 경로의 목표는 지도 밖")
	var edge := map._goal_arrow_position(target)
	var frame_center := Rect2(Vector2(11, 26), map.size - Vector2(22, 37)).get_center()
	_check(Rect2(Vector2.ZERO, map.size).has_point(edge), "화살표는 지도 안")
	_check((edge - frame_center).normalized().is_equal_approx((target - edge).normalized()), "화살표 방향")
	map.heading_up = true
	var ahead := map.map_point(map.vehicle_position + Vector2(10, 0))
	_check(ahead.is_equal_approx(map.map_point(map.vehicle_position) + Vector2(0, -6)), "진행 방향을 위로 회전")
	map.update_vehicle(Vector3(201, 0, -40), 0.0)
	_check(is_equal_approx(map.progress_m, 240.0) and map.progress_segment == 1, "두 번째 구간 투영")
	await process_frame
	map.configure({})
	_check(map.route_points.is_empty() and map.progress_m == 0.0 and not map.has_goal, "자유 주행에 기존 경로가 남지 않음")
	await process_frame
	if not failed:
		print("ROUTE MINIMAP OK")
	quit(int(failed))


## 실패한 조건을 출력하고 나머지 조건도 계속 검사한다.
func _check(condition: bool, message: String) -> void:
	if not condition:
		failed = true
		printerr("ROUTE MINIMAP FAIL: ", message)
