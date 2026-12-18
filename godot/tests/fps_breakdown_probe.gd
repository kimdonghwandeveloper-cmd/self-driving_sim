# 여수 코스 프레임 원인 측정(측정만 하고 실패로 끝내지 않음). 실제 창에서 돌린다(헤드리스 아님).
# 차를 세운 같은 시점에서 기준값을 재고, 화면 노드·그림자·환경 효과를 하나씩 끈 뒤 다시 잰다.
# 실행: godot --path godot --resolution 1600x900 --script res://tests/fps_breakdown_probe.gd -- [--course=<코스>]
extends SceneTree

const Drive = preload("res://presentation/drive_screen.gd")
## 셰이더 컴파일·첫 그림자를 버리는 프레임 수.
const WARMUP_FRAMES := 150
## 항목마다 버리는 프레임과 재는 프레임 수.
const SETTLE_FRAMES := 15
const SAMPLE_FRAMES := 60

var course := "map:assets/maps/yeosu/shuttle.toml"
## 참이면 약한 가속으로 움직이면서 잰다.
var moving := false
## 참이면 기준값만 재고 끝낸다.
var base_only := false
var drive: Node3D


## 인자를 읽고 측정을 시작한다.
func _init() -> void:
	for arg in OS.get_cmdline_user_args():
		if arg.begins_with("--course="):
			course = arg.trim_prefix("--course=")
		elif arg == "--move":
			moving = true
		elif arg == "--base-only":
			base_only = true
	call_deferred("_run")


## 주행 화면을 열고 기준값과 항목별 값을 차례로 출력한다.
func _run() -> void:
	drive = Drive.new()
	root.add_child(drive)
	drive.start(course)
	if not drive.failure.is_empty():
		printerr("BREAKDOWN FAIL: " + drive.failure)
		quit(1)
		return
	if not drive.is_preview:
		drive.vehicle.set("read_input", false)
		if moving:
			drive.vehicle.call("send_command", "engine_toggle")
			drive.vehicle.call("send_command", "gear_drive")
			drive.vehicle.call("set_manual_input", 0.25, 0.0, 0.0)
	RenderingServer.viewport_set_measure_render_time(root.get_viewport_rid(), true)
	for i in WARMUP_FRAMES:
		await process_frame
	var base := await _measure()
	print("BREAKDOWN base %s" % _line(base))
	if base_only:
		quit(0)
		return
	if moving:
		_time_calls()
		await _part_steps()
		await _process_steps(base)
		quit(0)
		return
	_print_tree()
	for target in _targets():
		var node: Node3D = target
		node.visible = false
		var result := await _measure()
		node.visible = true
		print("BREAKDOWN hide %-40s %s gain=%+.1f fps" % [_path(node), _line(result), result.fps - base.fps])
	await _environment_steps(base)
	quit(0)


## 끌 후보: 주행 화면과 장면 내용의 보이는 3D 자식, 그리고 그 한 단계 아래 자식.
func _targets() -> Array:
	var list := []
	var parents: Array = [drive]
	if drive.get("scene_content") != null:
		parents.append(drive.scene_content)
		for child in drive.scene_content.get_children():
			if child.get_child_count() > 1:
				parents.append(child)
	for parent: Node in parents:
		for child in parent.get_children():
			if child is Node3D and child.visible and child != drive.get("scene_content") and not (child is Camera3D):
				list.append(child)
	return list


## 그림자와 환경 효과를 하나씩 끄고 잰다.
func _environment_steps(base: Dictionary) -> void:
	for light in _all(drive, "DirectionalLight3D"):
		if light.shadow_enabled:
			light.shadow_enabled = false
			var result := await _measure()
			light.shadow_enabled = true
			print("BREAKDOWN no-shadow %-34s %s gain=%+.1f fps" % [_path(light), _line(result), result.fps - base.fps])
	var environment: Environment = root.get_viewport().find_world_3d().environment
	if environment == null:
		return
	for property in ["ssao_enabled", "ssil_enabled", "sdfgi_enabled", "glow_enabled", "fog_enabled", "volumetric_fog_enabled", "ssr_enabled"]:
		if environment.get(property):
			environment.set(property, false)
			var result := await _measure()
			environment.set(property, true)
			print("BREAKDOWN env-off %-36s %s gain=%+.1f fps" % [property, _line(result), result.fps - base.fps])


## 일정 프레임 동안 프레임 시간·CPU/GPU 그리기 시간·물리 시간·그리기 호출 수를 평균 낸다.
func _measure() -> Dictionary:
	for i in SETTLE_FRAMES:
		await process_frame
	var viewport := root.get_viewport_rid()
	var sums := {"frame": 0.0, "cpu": 0.0, "gpu": 0.0, "physics": 0.0, "process": 0.0, "ticks": 0.0, "draws": 0.0, "prims": 0.0, "objects": 0.0}
	var last := Time.get_ticks_usec()
	for i in SAMPLE_FRAMES:
		await process_frame
		var now := Time.get_ticks_usec()
		sums.frame += (now - last) / 1000.0
		last = now
		sums.cpu += RenderingServer.viewport_get_measured_render_time_cpu(viewport)
		sums.gpu += RenderingServer.viewport_get_measured_render_time_gpu(viewport)
		sums.physics += Performance.get_monitor(Performance.TIME_PHYSICS_PROCESS) * 1000.0
		sums.process += Performance.get_monitor(Performance.TIME_PROCESS) * 1000.0
		sums.draws += Performance.get_monitor(Performance.RENDER_TOTAL_DRAW_CALLS_IN_FRAME)
		sums.prims += Performance.get_monitor(Performance.RENDER_TOTAL_PRIMITIVES_IN_FRAME)
		sums.objects += Performance.get_monitor(Performance.RENDER_TOTAL_OBJECTS_IN_FRAME)
	for key in sums:
		sums[key] /= SAMPLE_FRAMES
	sums["fps"] = 1000.0 / sums.frame
	return sums


## 측정값 한 줄 문자열.
func _line(r: Dictionary) -> String:
	return "fps=%5.1f frame=%6.2fms cpu=%6.2fms gpu=%6.2fms physics=%6.2fms process=%6.2fms draws=%6d prims=%9d objects=%6d" % [
		r.fps, r.frame, r.cpu, r.gpu, r.physics, r.process, int(r.draws), int(r.prims), int(r.objects)]


## 장면 내용의 자식 노드 이름·종류·하위 노드 수를 출력한다.
func _print_tree() -> void:
	for target in _targets():
		print("BREAKDOWN node %-40s %s descendants=%d meshes=%d" % [_path(target), target.get_class(), _count(target), _all(target, "MeshInstance3D").size() + _all(target, "MultiMeshInstance3D").size()])


## 주행 화면 기준 상대 경로.
func _path(node: Node) -> String:
	return str(drive.get_path_to(node))


## 하위 노드 수.
func _count(node: Node) -> int:
	var total := 0
	for child in node.get_children():
		total += 1 + _count(child)
	return total


## 지정 클래스의 하위 노드를 모두 모은다.
func _all(node: Node, kind: String) -> Array:
	var found := []
	for child in node.get_children():
		if child.is_class(kind):
			found.append(child)
		found.append_array(_all(child, kind))
	return found


## 매 프레임 처리(_process)를 하는 노드를 하나씩 멈추고 잰다(움직이는 측정 전용).
func _process_steps(base: Dictionary) -> void:
	for node in _processing(drive):
		node.set_process(false)
		var result := await _measure()
		node.set_process(true)
		print("BREAKDOWN no-process %-34s %-20s %s gain=%+.1f fps" % [_path(node), node.get_script().resource_path.get_file() if node.get_script() else node.get_class(), _line(result), result.fps - base.fps])


## _process를 켠 하위 노드(자신 포함)를 모은다.
func _processing(node: Node) -> Array:
	var found := []
	if node.is_processing():
		found.append(node)
	for child in node.get_children():
		found.append_array(_processing(child))
	return found


## 움직이는 중 _process가 부르는 호출을 하나씩 20번 불러 평균 시간을 출력한다.
func _time_calls() -> void:
	var v: Node = drive.vehicle
	var calls := {
		"vehicle.body_pose": func(): v.call("body_pose"),
		"vehicle.speed_kmh": func(): v.call("speed_kmh"),
		"vehicle.autopilot_status": func(): v.call("autopilot_status"),
		"vehicle.last_impact": func(): v.call("last_impact"),
		"vehicle.scenario_hazards": func(): v.call("scenario_hazards"),
		"vehicle.evaluation_metrics": func(): v.call("evaluation_metrics"),
		"vehicle.in_contact": func(): v.call("in_contact"),
		"drive.on_road": func(): drive.on_road(v.position),
		"drive.park_lanes.usage_at": func(): drive.park_lanes.usage_at(v.position, true) if drive.park_lanes != null else null,
		"drive._update_hazards": func(): drive._update_hazards(v.call("scenario_hazards")),
		"drive._refresh_dashboard": func(): drive._refresh_dashboard(""),
		"drive._apply_body_pose": func(): drive._apply_body_pose(v.call("body_pose")),
	}
	for name in calls:
		var started := Time.get_ticks_usec()
		for i in 20:
			calls[name].call()
		print("BREAKDOWN call %-32s %8.3f ms" % [name, (Time.get_ticks_usec() - started) / 20000.0])


## 주행 화면 _process를 끄고 한 부분만 매 프레임 다시 불러 어느 부분이 느린지 잰다.
var _part := Callable()


## 부분별 측정.
func _part_steps() -> void:
	var v: Node = drive.vehicle
	var parts := {
		"none": Callable(),
		"body_pose": func(): drive._apply_body_pose(v.call("body_pose")),
		"hud_text": func(): drive.hud.text = "%5.1f km/h 기어 D\n입력 외부" % v.call("speed_kmh"),
		"dashboard": func(): drive._refresh_dashboard(""),
		"hazards": func(): drive._update_hazards(v.call("scenario_hazards")),
		"minimap_redraw": func(): drive.dashboard.minimap.queue_redraw(),
		"minimap_progress": func(): drive.dashboard.minimap._update_progress(),
		"large_map_progress": func(): drive.dashboard.large_map._update_progress(),
		"overlay_progress": func(): drive.route_overlay._last_bucket = -1; drive.route_overlay.update_progress(drive.dashboard.minimap.progress_m),
		"stop_hint": func(): drive.park_stops.hint(v.position, 0.0) if drive.park_stops != null else null,
		"full_process": func(): drive._process(0.016),
	}
	var pts := 0
	for line in drive.dashboard.minimap.lines:
		pts += line.size()
	print("BREAKDOWN minimap lines=%d points=%d route_points=%d" % [drive.dashboard.minimap.lines.size(), pts, drive.dashboard.minimap.route_points.size()])
	drive.set_process(false)
	for name in parts:
		_part = parts[name]
		var result := await _measure()
		print("BREAKDOWN part %-16s %s" % [name, _line(result)])
	_part = Callable()
	drive.set_process(true)


## 측정용 부분 호출을 매 프레임 실행한다.
func _process(_delta: float) -> bool:
	if _part.is_valid():
		_part.call()
	return false
