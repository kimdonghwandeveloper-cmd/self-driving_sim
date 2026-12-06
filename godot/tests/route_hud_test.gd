extends SceneTree
## 회전 거리, 목적지 기준, 이탈 경계와 자유 주행에서의 숨김을 검사한다.

const Dashboard = preload("res://presentation/drive_dashboard.gd")
var failed := false


## 계기판이 트리에 진입한 뒤 정해진 경로의 안내를 확인한다.
func _initialize() -> void:
	call_deferred("_run")


## 실제 목표가 경로 메시 끝보다 앞에 있는 코스에서 시작·회전·도착을 확인한다.
func _run() -> void:
	var dashboard := Dashboard.new()
	root.add_child(dashboard)
	dashboard.configure_course({
		"route": {
			"points": PackedVector3Array([Vector3.ZERO, Vector3(140, 0, 0), Vector3(140, 0, 200)]),
			"distances_m": PackedFloat32Array([0, 140, 340]),
		},
		"turns": [{"kind": "straight", "distance_m": 60.0}, {"kind": "right", "distance_m": 140.0}],
		"goal": {"position": Vector3(140, 0, 180)},
	})
	dashboard.update_vehicle(Vector3(20, 30, 0), 0.0)
	_check(dashboard.route_hint.text == "다음: 우회전 120 m", "다음 회전과 경로 거리")
	dashboard.update_vehicle(Vector3(20, 0, -15), 0.0)
	_check(dashboard.route_hint.text == "다음: 우회전 120 m", "15m 경계에서는 이탈 아님")
	dashboard.update_vehicle(Vector3(20, 0, -15.1), 0.0)
	_check(dashboard.route_hint.text == "경로 이탈", "15m 초과 시 이탈")
	dashboard.update_vehicle(Vector3(140, 0, 129), 0.0)
	_check(dashboard.route_hint.text == "목적지까지 51 m", "회전 이후 남은 경로 거리")
	dashboard.update_vehicle(Vector3(140, 0, 130), 0.0)
	_check(dashboard.route_hint.text == "목적지 부근", "경로 끝이 아닌 실제 목표 기준 50m")
	dashboard.configure_course({})
	_check(not dashboard.route_hint.visible and dashboard.route_hint.text.is_empty(), "자유 주행에서 안내 숨김")
	if not failed:
		print("ROUTE HUD OK")
	quit(int(failed))


## 실패한 조건을 출력하고 나머지 조건도 검사한다.
func _check(condition: bool, message: String) -> void:
	if not condition:
		failed = true
		printerr("ROUTE HUD FAIL: ", message)
