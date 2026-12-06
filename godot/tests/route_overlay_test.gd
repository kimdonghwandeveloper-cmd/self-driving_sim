extends SceneTree
## 경사에서 안내 띠 높이·표시 범위·메시 재사용과 시각 전용 처리를 검사한다.

const RouteOverlay = preload("res://presentation/route_overlay.gd")
var failed := false


## 안내선을 생성해 정점과 갱신 규칙을 검증한다.
func _initialize() -> void:
	var overlay := RouteOverlay.new()
	root.add_child(overlay)
	var route := {
		"points": PackedVector3Array([Vector3.ZERO, Vector3(200, 0, 0)]),
		"distances_m": PackedFloat32Array([0, 200]),
	}
	overlay.configure({
		"route": route,
		"turns": [{"kind": "left", "distance_m": 60.0}],
	}, _slope)
	overlay.update_progress(9.0)
	_check(overlay.mesh != null, "경로 메시 생성")
	if overlay.mesh != null:
		var initial := overlay.mesh
		var vertices: PackedVector3Array = initial.surface_get_arrays(0)[Mesh.ARRAY_VERTEX]
		var ribbon_count := vertices.size() - 3
		_check(ribbon_count > 0 and ribbon_count % 6 == 0, "띠와 회전 화살표가 함께 생성됨")
		for i in range(vertices.size()):
			var point := vertices[i]
			var arrow := i >= ribbon_count
			var label := "화살표" if arrow else "띠"
			_check(point.x >= 10.0 and point.x <= 89.0, label + " 표시 거리")
			_check(is_equal_approx(point.y, _slope(point.x, point.z) + 0.032 + (0.005 if arrow else 0.0)), label + " 도로와의 높이 차")
			if not arrow:
				_check(is_equal_approx(absf(point.z), 0.3), "띠의 반폭")
		overlay.update_progress(9.5)
		_check(overlay.mesh == initial, "같은 구간의 메시 재사용")
		overlay.update_progress(11.0)
		_check(overlay.mesh != initial, "이동 후 메시 갱신")
		overlay.update_progress(200.0)
		_check(overlay.mesh == null, "경로 끝에서 제거")
	_check(overlay.get_child_count() == 0, "충돌 노드 없음")
	overlay.configure({}, Callable())
	_check(not overlay.has_route(), "자유 주행에는 안내 없음")
	overlay.free()
	if not failed:
		print("ROUTE OVERLAY OK")
	quit(int(failed))


## 합성 경사 함수로 각 정점의 목표 높이를 계산한다.
func _slope(x: float, z: float) -> float:
	return x * 0.1 + z * 0.05


## 실패 조건을 모아 마지막에 비정상 종료한다.
func _check(condition: bool, message: String) -> void:
	if not condition:
		failed = true
		printerr("ROUTE OVERLAY FAIL: ", message)
