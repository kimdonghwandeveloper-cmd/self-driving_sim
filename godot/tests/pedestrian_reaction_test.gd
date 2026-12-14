extends SceneTree

const Drive = preload("res://presentation/drive_screen.gd")

## 주행 화면을 만들 수 있도록 트리 초기화 뒤 시험한다.
func _initialize() -> void:
	call_deferred("_run")

## 시나리오 C에서 제동하지 않은 경우 근접 경고부터 충돌·재시작까지 확인한다.
func _run() -> void:
	var drive := Drive.new()
	root.add_child(drive)
	drive.start("scenario:assets/scenarios/scenario-c-hazard.toml")
	var vehicle: Node3D = drive.vehicle
	vehicle.set("read_input", false)
	vehicle.set("result_dir", "user://pedestrian-reaction-test")
	vehicle.call("scenario_control", "start")
	vehicle.call("send_command", "engine_toggle")
	vehicle.call("send_command", "gear_drive")
	var saw_near := false
	var saw_hit := false
	for i in 1200:
		var speed := float(vehicle.call("speed_mps"))
		vehicle.call("set_manual_input", 0.6 if speed < 4.0 else 0.0, 0.0, 0.0)
		await physics_frame
		var person := drive.hazard_nodes.get("pedestrian") as Node3D
		if person == null:
			continue
		if drive.dashboard.alert.text.contains("보행자 근접"):
			saw_near = person.get_node("LeftArm").rotation.x > 1.5
		if drive.dashboard.alert.text.contains("보행자 충돌"):
			saw_hit = person.get_node("Torso").rotation.x < -0.5
			break
	var status: Dictionary = vehicle.call("scenario_status")
	var ok := saw_near and saw_hit and int(status.collisions) == 1
	if not str(status.result_path).is_empty():
		DirAccess.remove_absolute(status.result_path)
	vehicle.call("scenario_control", "restart")
	await process_frame
	await process_frame
	ok = ok and not drive.dashboard.alert.text.contains("보행자")
	print("PEDESTRIAN REACTION near=", saw_near, " hit=", saw_hit, " collisions=", status.collisions, " ok=", ok)
	drive.free()
	quit(0 if ok else 1)
