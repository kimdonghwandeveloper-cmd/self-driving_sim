extends SceneTree
## 여수 셔틀 코스에서 자율 주행 켜기 조건, 운전자 제동으로 넘겨받기, 정류장 정차와 도착까지의 자율 운행을 검사한다.

const Drive = preload("res://presentation/drive_screen.gd")
var ok := true

## 메뉴가 초기화된 다음 셔틀 코스를 연다.
func _initialize() -> void:
	call_deferred("_run")

## 실패 사유를 출력하고 결과에 반영한다(앞선 실패와 관계없이 계속 검사한다).
func _check(condition: bool, message: String) -> void:
	if not condition:
		printerr("AUTOPILOT 실패: ", message)
		ok = false

## 켜기 거부 → 켜기 → 제동 키로 해제 → 시작 위치 복귀 → 끝까지 자율 운행 순서로 검사한다.
func _run() -> void:
	var app := preload("res://main.tscn").instantiate()
	root.add_child(app)
	await process_frame
	var index: int = app.screen.course_names.find(Drive.YEOSU_SHUTTLE_COURSE)
	_check(index >= 0, "셔틀 코스 누락")
	app.screen.courses.select(index)
	app.screen._open_course()
	var drive: Drive = app.screen
	var vehicle: Node3D = drive.vehicle
	_check(drive.failure.is_empty(), "코스 실패 " + drive.failure)
	var status: Dictionary = vehicle.call("autopilot_status")
	_check(bool(status.available) and int(status.stop_count) == 2, "정류장 연결 %s" % status)
	_check(str(vehicle.call("set_autopilot", true)) == "engine_off", "시동 전 켜기 거부")
	vehicle.set("read_input", false)
	vehicle.call("send_command", "engine_toggle")
	for tick in 8:
		await physics_frame
	var refusal := str(vehicle.call("set_autopilot", true))
	_check(refusal == "not_drive", "P에서 켜기 거부: " + refusal)
	vehicle.call("send_command", "gear_drive")
	await physics_frame
	_check(str(vehicle.call("set_autopilot", true)) == "", "D에서 켜기")

	# 운전자가 제동 키를 누르면 그 틱에 해제되고 사유가 남는다.
	for tick in 192:
		await physics_frame
	_check(float(vehicle.call("speed_mps")) > 2.0, "자율 출발")
	vehicle.set("read_input", true)
	await physics_frame
	await physics_frame
	var key := InputEventKey.new()
	key.physical_keycode = KEY_S
	key.pressed = true
	Input.parse_input_event(key)
	await physics_frame
	await physics_frame
	status = vehicle.call("autopilot_status")
	_check(not bool(status.engaged) and str(status.last_reason) == "brake", "제동 인계 %s" % status)
	_check(drive.command_notice.contains("제동 입력"), "해제 안내 " + drive.command_notice)
	key.pressed = false
	Input.parse_input_event(key)
	vehicle.set("read_input", false)
	# read_input을 바꾼 다음 틱에 수동 입력이 비워지므로 그 뒤에 제동을 넣는다.
	await physics_frame
	vehicle.call("set_manual_input", 0.0, 1.0, 0.0)
	for tick in 256:
		await physics_frame
	_check(absf(float(vehicle.call("speed_mps"))) < 0.01, "넘겨받은 뒤 정지")
	vehicle.call("send_command", "reset_course")
	await physics_frame
	vehicle.call("set_manual_input", 0.0, 0.0, 0.0)
	status = vehicle.call("autopilot_status")
	_check(int(status.releases) == 0, "복귀 뒤 해제 기록 초기화")

	# 처음부터 끝까지 자율 운행: 정류장 두 곳 정차(화면 쪽 승하차 판정 포함), 접촉 없음, 도착 결과.
	_check(str(vehicle.call("set_autopilot", true)) == "", "복귀 뒤 다시 켜기")
	var touched := false
	var dwell_seen := false
	for tick in 64 * 600:
		await physics_frame
		touched = touched or bool(vehicle.call("in_contact"))
		status = vehicle.call("autopilot_status")
		dwell_seen = dwell_seen or str(status.status) == "dwelling"
		if str(status.status) == "arrived":
			break
	await process_frame
	_check(str(status.status) == "arrived", "도착 %s" % status)
	_check(int(status.stops_served) == 2 and drive.park_stops.served == 2, "정류장 정차 %d · 화면 %d" % [status.stops_served, drive.park_stops.served])
	_check(dwell_seen and not touched, "정차 %s · 접촉 %s" % [dwell_seen, touched])
	_check(bool(vehicle.call("is_goal_reached")), "목표 도달")
	_check(drive.arrival_panel.visible and drive.arrival_panel.lines.text.contains("자율 주행 해제 없음"), "도착 결과 " + drive.arrival_panel.lines.text)
	_check(Drive.autopilot_text(status).contains("도착"), "HUD 문구 " + Drive.autopilot_text(status))
	print("AUTOPILOT ", ok, " 시간 ", snapped(float(vehicle.call("tick_count")) / 64.0, 0.1), "초")
	app.free()
	quit(0 if ok else 1)
