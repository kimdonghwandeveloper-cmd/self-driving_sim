# 목표 도달 결과 창: 도달 신호에 차량이 멈추고 결과(시간·거리·경로 이탈·충돌)와 다음 행동 버튼이 보이는지 확인한다. 성공 0 / 실패 1.
# 실행: godot --headless --fixed-fps 64 --path godot --script res://tests/arrival_result_test.gd
extends SceneTree

const Drive = preload("res://presentation/drive_screen.gd")
const ArrivalPanel = preload("res://presentation/arrival_panel.gd")
const ROUTE := "map:testdata/yeosu-expo/route-junctions.toml"

var failures := PackedStringArray()

## 확장을 확인하고 검사를 시작한다.
func _init() -> void:
	if not ClassDB.class_exists("SimVehicle"):
		printerr("ARRIVAL RESULT FAIL: Rust 확장이 등록되지 않았습니다.")
		quit(1)
		return
	call_deferred("_run")

## 결과 글 형식, 도달 전 숨김, 도달 신호 뒤 표시·정지·버튼 요청을 차례로 본다.
func _run() -> void:
	var text := ArrivalPanel.format_result({"elapsed_s": 75.4, "distance_m": 412.6, "avg_cte_m": 0.31, "max_cte_m": 1.2, "impacts": 0})
	_check(text.contains("1분 15초") and text.contains("413 m") and text.contains("평균 0.31 m") and text.contains("충돌 없이"), "결과 글 형식: " + text)
	_check(ArrivalPanel.format_result({"impacts": 2}).contains("2회"), "충돌 횟수 표시")
	var drive := Drive.new()
	root.add_child(drive)
	drive.start(ROUTE)
	_check(drive.failure.is_empty() and drive.fallback_notice.is_empty(), "지도 코스가 열리지 않음: " + drive.failure + drive.fallback_notice)
	for i in 4:
		await physics_frame
	_check(not drive.arrival_panel.visible, "도달 전에 결과 창이 보임")
	var restarted := []
	drive.restart_requested.connect(func(course: String): restarted.append(course))
	var to_map := []
	drive.map_requested.connect(func(): to_map.append(true))
	drive.vehicle.emit_signal("goal_reached", 75.4, 0.31, 1.2, 0)
	await process_frame
	_check(drive.arrival_panel.visible, "도달 신호 뒤 결과 창이 보이지 않음")
	_check(drive.arrival_panel.lines.text.contains("주행 거리"), "결과 창 내용 없음")
	_check(not bool(drive.vehicle.get("read_input")), "도달 뒤에도 운전자 입력을 받음")
	drive.vehicle.call("send_command", "engine_toggle")
	drive.vehicle.call("send_command", "gear_drive")
	for i in 64:
		await physics_frame
	_check(absf(float(drive.vehicle.call("speed_mps"))) < 0.05, "도달 뒤 제동으로 서 있지 않음")
	drive.arrival_panel.restart_button.pressed.emit()
	_check(restarted == [ROUTE], "다시 주행이 같은 코스를 요청하지 않음: %s" % [restarted])
	drive.arrival_panel.map_button.pressed.emit()
	_check(to_map.size() == 1, "다른 경로 선택 요청 없음")
	drive.free()
	if failures.is_empty():
		print("ARRIVAL RESULT OK: 결과 글 · 도달 전 숨김 · 도달 뒤 표시·제동 정지 · 다시 주행·지도 요청")
		quit(0)
	else:
		for message in failures:
			printerr("ARRIVAL RESULT FAIL: " + message)
		quit(1)

## 실패 항목을 모은다.
func _check(condition: bool, message: String) -> void:
	if not condition:
		failures.append(message)
