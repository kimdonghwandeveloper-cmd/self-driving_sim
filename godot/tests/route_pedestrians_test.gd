extends SceneTree

const Drive = preload("res://presentation/drive_screen.gd")
const ROUTE := "map:testdata/yeosu-expo/route-junctions.toml"

## 물리 프레임을 받을 수 있을 때 주행 시험을 시작한다.
func _initialize() -> void:
	call_deferred("_run")

## 같은 지도 경로를 같은 틱에 시작하고 길가·횡단 보행자와 모델 동작, 비활성 설정을 확인한다.
func _run() -> void:
	var drive := Drive.new()
	root.add_child(drive)
	drive.start(ROUTE)
	var vehicle: Node3D = drive.vehicle
	vehicle.set("read_input", false)
	var replay: Node3D = ClassDB.instantiate("SimVehicle")
	replay.set("course", ROUTE)
	replay.set("read_input", false)
	root.add_child(replay)
	var initial: Array = vehicle.call("scenario_hazards")
	var ok := initial.size() > 1 and initial.size() <= 32
	var walk := false
	var cross := false
	for person: Dictionary in initial:
		walk = walk or str(person.id).begins_with("walk-")
		cross = cross or str(person.id).begins_with("cross-")
	for i in 64:
		await physics_frame
		ok = ok and vehicle.call("scenario_hazards") == replay.call("scenario_hazards")
	await process_frame
	ok = ok and vehicle.call("scenario_hazards") != initial and walk and cross
	ok = ok and drive.hazard_nodes.size() == initial.size()
	for node: Node3D in drive.hazard_nodes.values():
		ok = ok and node.has_node("LeftLeg") and node.has_node("RightArm")
	ok = ok and vehicle.call("evaluation_metrics").get("pedestrian_collisions", -1) == 0
	var config := "user://pedestrian-test-%s" % OS.get_process_id()
	DirAccess.make_dir_recursive_absolute(config)
	var file := FileAccess.open(config + "/pedestrians.toml", FileAccess.WRITE)
	file.store_string("enabled = false\n")
	file.close()
	var disabled: Node3D = ClassDB.instantiate("SimVehicle")
	disabled.set("course", ROUTE)
	disabled.set("config_dir", config)
	root.add_child(disabled)
	ok = ok and disabled.call("is_ready") and disabled.call("scenario_hazards").is_empty()
	DirAccess.remove_absolute(config + "/pedestrians.toml")
	DirAccess.remove_absolute(config)
	disabled.free()
	replay.free()
	drive.free()
	print("ROUTE PEDESTRIANS ", ok, " count=", initial.size())
	quit(0 if ok else 1)
