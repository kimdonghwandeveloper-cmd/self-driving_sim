extends Node3D
## Rust 차량 또는 정지 미리보기에 코스·실내·카메라·HUD를 연결한다.

const Preview = preload("res://preview/vehicle_preview.gd")
const CourseMesh = preload("res://presentation/course_mesh.gd")
const RouteOverlay = preload("res://presentation/route_overlay.gd")
const Visual = preload("res://presentation/vehicle_visual.gd")
const Rig = preload("res://presentation/camera_rig.gd")
const Dashboard = preload("res://presentation/drive_dashboard.gd")
const ArrivalPanel = preload("res://presentation/arrival_panel.gd")
## GLB의 미터 원점을 공유하는 여수 고정 코스. 저장 경로는 시작점이 달라 이 배경을 쓰지 않는다.
const YEOSU_COURSE := "map:testdata/yeosu-expo/course.toml"
const YEOSU_ELEVATION_COURSE := "map:testdata/yeosu-expo/elevation-course.toml"
## 사용자 제작 맵의 도로 면을 그대로 노면·연석으로 쓰는 여수 코스. 배경 GLB와 같은 원점을 쓴다.
const YEOSU_CUSTOM_ROADS_COURSE := "map:testdata/yeosu-expo/custom-roads.toml"
const YEOSU_PARK_COURSE := "map:assets/maps/yeosu/park.toml"
const YEOSU_SHUTTLE_COURSE := "map:assets/maps/yeosu/shuttle.toml"
const YeosuStops = preload("res://presentation/yeosu_stops.gd")
const YeosuLanes = preload("res://presentation/yeosu_lanes.gd")
const WALK_NOTICE := "보행 전용 구역 진입 · 즉시 정차하세요"
## 내 맵 도로 코스에서 차가 도로 면 밖(열린 막다른 끝 너머)에 있을 때 HUD에 보일 안내와 도로 면 격자 칸 크기(m).
const OFF_ROAD_NOTICE := "도로 이탈 · 맵 도로 밖입니다"
const ROAD_CELL_M := 20.0
const YEOSU_BACKGROUND = preload("res://assets/maps/yeosu-expo/background.glb")
## 기존 사용자 맵 배경을 바꾸지 않고 컨벤션 통로 코스에서만 별도 정렬 배경을 연다.
const CONVENTION_BACKGROUND_PATH := "res://assets/maps/yeosu-expo/convention-background.glb"
const CONVENTION_PREFIX := "map:testdata/yeosu-expo/convention/"
const CONVENTION_COURSES := {
	"north-access": "북측 진입로", "central-gallery": "중앙 갤러리 통로",
	"south-plaza": "남측 광장 진입로", "west-link": "서측 연결 통로",
	"east-plaza": "동측 광장 연결로", "west-crossing": "국제관 서측 횡단 통로",
}

## 코스 범위 밖으로 바닥을 더 까는 여백(m).
const GROUND_MARGIN_M := 300.0
## HUD에 보일 입력 장치·시점 이름(계약 값 → 한국어).
const INPUT_NAMES := {"keyboard": "키보드", "gamepad": "게임패드", "manual": "외부 입력", "none": "없음"}
const VIEW_NAMES := {"front": "전방", "rear": "후방", "left": "좌측", "right": "우측"}
## 외부(디버그) 시점에서 보이는 차체가 임시 모델임을 알리는 문구.
const EXTERIOR_NOTICE := "탑다운 외부 시점 · 차체 외관은 임시 모델입니다"
## 1인칭 전방이 아닌 시점일 때 시선과 진행 방향이 다름을 알리는 문구.
const SIDE_VIEW_NOTICE := "현재 시선은 차량 전방과 다릅니다"
## 충돌 뒤 HUD에 충격 크기를 보이는 시간(물리 틱 수, 64 Hz에서 3초, 표시용 임시값, 2-7).
const IMPACT_SHOW_TICKS := 192
## 충격 크기 줄. 크기는 임시값으로 계산한 값이라 실제 충돌 거동이 아님을 함께 알린다.
const IMPACT_TEXT := "충돌 · 속도 변화 %.1f m/s · 충격량 %.1f kN·s (임시값, 실제 충돌 거동 아님)"
## HUD 이동 방향을 "정지"로 보일 속도 크기 상한(m/s, 표시용 임시값).
const MOVING_THRESHOLD_MPS := 0.01
## 자율 주행 상태(`SimVehicle.autopilot_status().status`)와 해제 사유의 화면 이름.
const AUTOPILOT_STATUS := {"cruising": "주행", "curve": "곡선 감속", "yielding": "보행자 양보", "approaching": "정차 준비", "dwelling": "정류장 정차", "arrived": "도착"}
const AUTOPILOT_REASONS := {"brake": "제동 입력", "steering": "조향 입력", "throttle": "가속 입력", "emergency": "비상 정지", "gear": "기어 조작", "engine": "시동 조작", "collision": "충돌", "off_route": "경로 이탈", "operator": "O 키로 끔", "reset": "시작 위치 복귀"}
const AUTOPILOT_REFUSALS := {"unavailable": "이 코스에서는 쓸 수 없습니다", "engine_off": "시동을 켜세요", "not_drive": "기어를 D로 두세요", "emergency": "비상 정지를 해제하세요", "off_route": "안내선 위에서 진행 방향으로 세우세요", "arrived": "이미 도착했습니다"}
## 지도 코스(`map:`)를 열지 못했을 때 대신 여는 개발 코스와 안내 문구(Bevy `--course map:` 대체와 같음, 4-6).
const FALLBACK_COURSE := "training"
## 보정 측정(2-5)을 보여 주는 코스와 그 상자 제목.
const CALIBRATION_COURSE := "calibration"
const CALIBRATION_TITLE := "보정 측정 · 시뮬레이터 임시값이며 실차 성능이 아닙니다"
const FALLBACK_NOTICE := "지도 코스를 열지 못해 개발 코스(training)로 대체했습니다.\n%s"
## 시나리오 선택 문자열 머리(`scenario:<저장소 루트 기준 파일>`, 5-1).
const SCENARIO_PREFIX := "scenario:"
## 시나리오 조작 키(주행 입력 설정 `config/input.toml`과 겹치지 않는 기능 키)와 화면 동작 이름.
const SCENARIO_KEYS := {KEY_F5: "go", KEY_F6: "pause", KEY_F7: "restart", KEY_F8: "end"}
## 단계별 조작 안내.
const SCENARIO_HELP := {
	"briefing": "F5 시작 · F8 종료",
	"running": "F6 일시정지 · F7 재시작 · F8 종료",
	"paused": "F5 계속 · F7 재시작 · F8 종료",
	"finished": "F7 다시 하기 · Esc 메뉴",
}
## 시나리오 메시지 글자색.
const SCENARIO_MESSAGE_COLOR := Color("ffd27a")
## 보행자 대체 객체(5-4) 색. 노면·장애물과 구분되는 주황.
const HAZARD_COLOR := Color("ff7a1a")
## 같은 코스를 다시 달리기를 요청한다(도착 결과 창).
signal restart_requested(course: String)
## 지도에서 다른 경로 고르기를 요청한다(도착 결과 창).
signal map_requested
## 메인 메뉴로 돌아가기를 요청한다(도착 결과 창).
signal menu_requested
var vehicle: Node3D
## 지금 달리는 코스 선택 문자열.
var current_course := ""
## 목표 도달 때 띄우는 결과 창.
var arrival_panel: PanelContainer
var rig: Node3D
## 차체 외관·실내(서스펜션 움직임을 받는다, 2-8).
var visual: Node3D
## 입석 카메라를 얹는 받침. 차체 기울기를 `body_follow`만큼 따라간다(외부 시점에서는 따라가지 않음).
var camera_mount := Node3D.new()
## 카메라가 차체 기울기를 따라가는 정도(계약 v1.9 `operator_view().body_follow`, 0 = 끔).
var body_follow := 0.0
var hud := Label.new()
var warnings_label := Label.new()
var notice := Label.new()
## 보정 코스에서만 보이는 측정 상자와 글자.
var calibration_box: PanelContainer
var calibration_label := Label.new()
## 시나리오 주행일 때만 보이는 안내 상자·글자·메시지와 조작 버튼(동작 이름 → 버튼).
var scenario_box: PanelContainer
var scenario_label := Label.new()
var scenario_message := Label.new()
var scenario_buttons := {}
## 보행자 대체 객체 표시 노드(이름 → 노드). 처음 보일 때 만들고, 사라지면 숨긴다.
var hazard_nodes := {}
var _pedestrian_styles := {}
var pedestrian_alert := ""
var is_preview := false
## 이번 주행에서 자율 주행을 한 번이라도 켰는지(도착 결과에 해제 요약을 붙인다).
var autopilot_used := false
var failure := ""
## 지도 코스 대신 개발 코스를 열었을 때의 안내. 대체하지 않았으면 빈 문자열.
var fallback_notice := ""
var dismiss := Button.new()
var scene_content: Node3D
var command_notice := ""
var command_notice_until := 0
## 코스 둘레 바닥. 코스 범위를 안 뒤 크기를 맞춘다.
var ground := MeshInstance3D.new()
## 도로 이탈 판정용 도로 면 격자(칸 → 그 칸에 걸친 면 다각형 목록). 내 맵 도로 코스에서만 채운다.
var road_cells := {}
var park_lanes: YeosuLanes
var park_stops: YeosuStops
## 실제 상태를 표시하는 전용 계기판.
var dashboard: Control
var route_overlay: RouteOverlay

## 전달받은 코스로 화면을 만들고 실패 시 메시를 생성하지 않는다.
func start(course_name: String, force_preview: bool = false) -> void:
	_environment()
	is_preview = force_preview or not ClassDB.class_exists("SimVehicle")
	current_course = course_name
	vehicle = _make_vehicle(course_name)
	if not is_preview and course_name.begins_with("map:") and not bool(vehicle.call("is_ready")):
		fallback_notice = FALLBACK_NOTICE % str(vehicle.call("last_error"))
		vehicle.free()
		vehicle = _make_vehicle(FALLBACK_COURSE)
	_ui()
	if vehicle.has_signal("goal_reached"):
		vehicle.connect("goal_reached", _on_goal_reached, CONNECT_DEFERRED)
	if not bool(vehicle.call("is_ready")):
		_fail(str(vehicle.call("last_error")))
		return
	var data: Dictionary = vehicle.call("course_data")
	if not data.get("ok", false):
		_fail(str(data.get("error", "코스 데이터 오류")))
		return
	scene_content = Node3D.new()
	add_child(scene_content)
	var course_mesh := CourseMesh.new()
	scene_content.add_child(course_mesh)
	var height_at := Callable(vehicle, "road_height") if data.get("has_elevation", false) else Callable()
	var far_height := Callable(vehicle, "terrain_height") if data.get("has_far_terrain", false) else Callable()
	course_mesh.build(data, height_at, far_height)
	if not is_preview and course_name.begins_with("map:"):
		for person: Dictionary in vehicle.call("scenario_hazards"):
			_pedestrian_styles[person.id] = _pedestrian_style(person, data.get("buildings", []))
	route_overlay = RouteOverlay.new()
	scene_content.add_child(route_overlay)
	route_overlay.configure(data, height_at)
	# 교육 시나리오는 절차 안내가 우선이므로 자유 주행용 노면 표식을 표시하지 않는다.
	route_overlay.visible = route_overlay.has_route() and not _has_scenario()
	ground.visible = not data.get("has_elevation", false)
	var bounds := CourseMesh.ground_bounds(data)
	if not is_preview and fallback_notice.is_empty():
		if course_name in [YEOSU_COURSE, YEOSU_CUSTOM_ROADS_COURSE]:
			bounds = _add_yeosu_background(bounds)
		elif course_name in [YEOSU_PARK_COURSE, YEOSU_SHUTTLE_COURSE]:
			var park := load("res://assets/maps/yeosu-expo/park.glb") as PackedScene
			bounds = _add_yeosu_background(bounds, park)
			_finish_park(scene_content.get_node("YeosuBackground"), course_mesh)
			park_stops = YeosuStops.new()
			scene_content.add_child(park_stops)
			park_stops.build()
			vehicle.connect("course_reset", park_stops.reset)
			_set_autopilot_stops()
			ground.material_override = CourseMesh.material(Color("619eb6"))
			ground.position.y = -0.6
			# 항만 수면이 주행 카메라의 원거리 절단면 안에서 끊기지 않게 한다.
			bounds = bounds.grow(3500.0)
		elif course_name.begins_with(CONVENTION_PREFIX):
			var convention_background := load(CONVENTION_BACKGROUND_PATH) as PackedScene
			bounds = _add_yeosu_background(bounds, convention_background)
	if (course_name == YEOSU_CUSTOM_ROADS_COURSE or park_lanes != null) and fallback_notice.is_empty():
		_index_road_areas(data)
	_fit_ground(bounds)
	visual = Visual.new()
	vehicle.add_child(visual)
	camera_mount.name = "CameraMount"
	vehicle.add_child(camera_mount)
	rig = Rig.new()
	camera_mount.add_child(rig)
	var view_settings: Dictionary = vehicle.call("operator_view")
	body_follow = clampf(float(view_settings.get("body_follow", 0.0)), 0.0, 1.0)
	rig.configure(view_settings)
	if far_height.is_valid():
		rig.camera.far = 5000.0
		get_world_3d().environment.fog_density = 0.00035
	if not is_preview:
		vehicle.connect("view_changed", rig.apply_view)
		vehicle.connect("debug_camera_toggled", rig.set_external)
		vehicle.connect("course_failed", _fail)
		vehicle.connect("command_rejected", _command_rejected)
		if vehicle.has_signal("autopilot_changed"):
			vehicle.connect("autopilot_changed", _on_autopilot_changed)
		rig.apply_view(str(vehicle.call("view")))
		rig.set_external(bool(vehicle.call("debug_camera")))
	var warnings := Array(vehicle.call("config_warnings"))
	if not fallback_notice.is_empty():
		warnings.push_front(fallback_notice)
	warnings_label.text = "\n".join(warnings)
	dismiss.visible = not warnings_label.text.is_empty()
	notice.text = "\n".join(vehicle.call("course_notices"))
	if route_overlay.visible:
		notice.text += "\nG: 노면 경로 안내 켜기/끄기"
	if data.get("has_elevation", false):
		notice.text += "\n지형 고도: Mapzen Terrain Tiles (약 30 m)"
	elif data.has("elevation_notice"):
		notice.text += "\n" + str(data.elevation_notice)
	calibration_box.visible = not is_preview and str(vehicle.get("course")) == CALIBRATION_COURSE
	scenario_box.visible = _has_scenario()
	if is_preview:
		notice.text += "\n정지 미리보기 · 1 전방 / 2 후방 / 3 좌측 / 4 우측 / C 외부"
	dashboard.configure_course(data)
	dashboard.add_notices(notice)
	_refresh_dashboard()

## `course_name` 코스의 Rust 차량(또는 정지 미리보기) 노드를 만들어 장면에 넣는다. 준비 결과는 `is_ready`로 본다.
## `scenario:<파일>`이면 차량의 `scenario` 속성에 파일을 넣고 코스는 시나리오 파일이 정한다.
func _make_vehicle(course_name: String) -> Node3D:
	var node: Node3D = Preview.new() if is_preview else ClassDB.instantiate("SimVehicle")
	if course_name.begins_with(SCENARIO_PREFIX):
		node.set("scenario", course_name.substr(SCENARIO_PREFIX.length()))
	else:
		node.set("course", course_name)
	add_child(node)
	return node

## 코스 면(`areas`) 다각형을 격자 칸에 나눠 담아 도로 이탈 판정에 쓴다.
func _index_road_areas(data: Dictionary) -> void:
	road_cells.clear()
	for area in data.get("areas", []):
		var polygon := PackedVector2Array()
		for point: Vector3 in area.boundary:
			polygon.append(Vector2(point.x, point.z))
		var box := Rect2(polygon[0], Vector2.ZERO)
		for point in polygon:
			box = box.expand(point)
		for x in range(floori(box.position.x / ROAD_CELL_M), floori(box.end.x / ROAD_CELL_M) + 1):
			for z in range(floori(box.position.y / ROAD_CELL_M), floori(box.end.y / ROAD_CELL_M) + 1):
				var cell := Vector2i(x, z)
				if not road_cells.has(cell):
					road_cells[cell] = []
				road_cells[cell].append(polygon)

## 지면 위치(x, z)가 도로 면 안인지 본다. 격자가 비어 있으면(다른 코스) 항상 도로 위로 본다.
func on_road(position_3d: Vector3) -> bool:
	if road_cells.is_empty():
		return true
	var point := Vector2(position_3d.x, position_3d.z)
	var cell := Vector2i(floori(point.x / ROAD_CELL_M), floori(point.y / ROAD_CELL_M))
	for polygon: PackedVector2Array in road_cells.get(cell, []):
		if Geometry2D.is_point_in_polygon(point, polygon):
			return true
	return false

## 항만·광장·교량의 포장과 시설명을 통합 맵에만 적용한다.
func _finish_park(park: Node3D, course_mesh: Node3D) -> void:
	park_lanes = YeosuLanes.new()
	park.add_child(park_lanes)
	park_lanes.build()
	var plaza := CourseMesh.textured("pavers", Color("938e84"), Color("e4dfcf"), 9.0)
	var apron := CourseMesh.textured("concrete", Color("8e9292"), Color("bfc3be"), 9.0)
	for key in ["ExpoSquare", "AquaSquare", "HotelCourt", "PortApron"]:
		var node := park.get_node(key) as MeshInstance3D
		node.material_override = apron if key == "PortApron" else plaza
	var paving := ShaderMaterial.new()
	paving.shader = preload("res://presentation/yeosu_roads.gdshader")
	for node in course_mesh.get_children():
		if node.has_meta("road_surface"):
			node.material_override = paving
	for sign in [
		["AQUA PLANET", Vector3(-43, 15, 507), 140.0, 0.035],
		["여수세계박람회 기념관", Vector3(-222, 10, 264), 54.0, 0.023],
		["SONO CALM", Vector3(480, 85, 918), -144.0, 0.048],
		["VENEZIA", Vector3(212, 57, 606.5), -15.0, 0.045],
		["UTOP MARINA", Vector3(123, 70, 725), 157.0, 0.028],
	]:
		var label := Label3D.new()
		label.text = sign[0]
		label.position = sign[1]
		label.rotation_degrees.y = sign[2]
		label.font_size = 64
		label.pixel_size = sign[3]
		label.outline_size = 5
		park.add_child(label)

## 시각 배경을 원점에 배치하고, 바닥이 배경 도로를 덮지 않도록 높이와 범위를 맞춘다.
func _add_yeosu_background(bounds: Rect2, background_scene: PackedScene = YEOSU_BACKGROUND) -> Rect2:
	var background := background_scene.instantiate() as Node3D
	background.name = "YeosuBackground"
	scene_content.add_child(background)
	# 사용자 제작 도로는 광장 안쪽의 보행로도 주행로로 쓰므로 전용 건물을 겹치지 않는다.
	if current_course != YEOSU_CUSTOM_ROADS_COURSE:
		preload("res://presentation/yeosu_convention.gd").new().install(background)
	ground.position.y = -0.10
	for mesh_node: MeshInstance3D in background.find_children("*", "MeshInstance3D", true, false):
		var box: AABB = mesh_node.global_transform * mesh_node.get_aabb()
		bounds = bounds.merge(Rect2(Vector2(box.position.x, box.position.z), Vector2(box.size.x, box.size.z)))
	return bounds

## 절차 생성 하늘·태양광(그림자)·보조광·옅은 안개와 바닥을 만든다.
func _environment() -> void:
	var sky_material := ProceduralSkyMaterial.new()
	sky_material.sky_top_color = Color("5d8fc4")
	sky_material.sky_horizon_color = Color("c3d5e2")
	sky_material.ground_bottom_color = Color("6b6f6a")
	sky_material.ground_horizon_color = Color("b9c3b5")
	sky_material.sun_angle_max = 20.0
	var sky := Sky.new()
	sky.sky_material = sky_material
	var environment := Environment.new()
	environment.background_mode = Environment.BG_SKY
	environment.sky = sky
	environment.ambient_light_source = Environment.AMBIENT_SOURCE_SKY
	environment.ambient_light_energy = 0.45
	if RenderingServer.get_current_rendering_method() == "gl_compatibility":
		# Compatibility 렌더러는 하늘 주변광·태양광이 과하게 밝게 나와 이전 단색 주변광 값과 약한 태양광을 쓴다.
		environment.ambient_light_source = Environment.AMBIENT_SOURCE_COLOR
		environment.ambient_light_color = Color("d8e1ea")
		environment.ambient_light_energy = 0.3
	environment.tonemap_mode = Environment.TONE_MAPPER_FILMIC
	environment.fog_enabled = true
	environment.fog_light_color = Color("bccbd6")
	environment.fog_density = 0.0012
	environment.fog_sky_affect = 0.3
	var world := WorldEnvironment.new()
	world.environment = environment
	add_child(world)
	var sun := DirectionalLight3D.new()
	sun.rotation_degrees = Vector3(-55, -35, 0)
	sun.light_energy = 0.85
	if RenderingServer.get_current_rendering_method() == "gl_compatibility":
		sun.light_energy = 0.6
	sun.shadow_enabled = true
	sun.directional_shadow_max_distance = 120.0
	add_child(sun)
	var fill := DirectionalLight3D.new()
	fill.rotation_degrees = Vector3(-35, 140, 0)
	fill.light_energy = 0.12
	add_child(fill)
	ground.mesh = PlaneMesh.new()
	ground.material_override = CourseMesh.textured("grass", Color("6f7f5f"), Color("8e9a74"), 12.0)
	ground.position.y = -0.002
	_fit_ground(Rect2(Vector2(-250, -250), Vector2(500, 500)))
	add_child(ground)

## 바닥이 코스 범위와 여백을 덮도록 크기·위치를 맞춘다(최소 500 m 사방).
func _fit_ground(bounds: Rect2) -> void:
	var size := (bounds.size + Vector2.ONE * GROUND_MARGIN_M * 2.0).max(Vector2(500, 500))
	(ground.mesh as PlaneMesh).size = size
	var center := bounds.get_center()
	ground.position = Vector3(center.x, ground.position.y, center.y)

## HUD와 닫을 수 있는 설정 경고 표시 영역을 배치한다.
func _ui() -> void:
	var canvas := CanvasLayer.new()
	add_child(canvas)
	var overlay := Control.new()
	overlay.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	overlay.mouse_filter = Control.MOUSE_FILTER_IGNORE
	canvas.add_child(overlay)
	dashboard = Dashboard.new()
	overlay.add_child(dashboard)
	dashboard.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	hud.visible = false
	overlay.add_child(hud)
	var messages := MarginContainer.new()
	messages.set_anchors_and_offsets_preset(Control.PRESET_TOP_LEFT)
	messages.offset_left = 20
	messages.offset_top = 68
	messages.offset_right = 500
	messages.mouse_filter = Control.MOUSE_FILTER_IGNORE
	overlay.add_child(messages)
	var column := VBoxContainer.new()
	column.add_theme_constant_override("separation", 6)
	column.mouse_filter = Control.MOUSE_FILTER_IGNORE
	messages.add_child(column)
	scenario_box = _backdrop()
	scenario_box.hide()
	column.add_child(scenario_box)
	var scenario_column := VBoxContainer.new()
	scenario_box.add_child(scenario_column)
	scenario_column.add_child(scenario_label)
	scenario_column.add_child(scenario_message)
	var row := HFlowContainer.new()
	scenario_column.add_child(row)
	for entry in [["go", "시작·계속 (F5)"], ["pause", "일시정지 (F6)"], ["restart", "재시작 (F7)"], ["end", "종료 (F8)"]]:
		var button := Button.new()
		button.text = entry[1]
		button.focus_mode = Control.FOCUS_NONE
		button.pressed.connect(_scenario_action.bind(entry[0]))
		row.add_child(button)
		scenario_buttons[entry[0]] = button
	calibration_box = _backdrop()
	calibration_box.hide()
	column.add_child(calibration_box)
	calibration_box.add_child(calibration_label)
	column.add_child(warnings_label)
	dismiss.text = "설정 경고 닫기"
	dismiss.pressed.connect(_dismiss_warnings)
	dismiss.size_flags_horizontal = Control.SIZE_SHRINK_BEGIN
	dismiss.focus_mode = Control.FOCUS_NONE
	column.add_child(dismiss)
	notice.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	notice.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	notice.add_theme_font_size_override("font_size", 12)
	dashboard.add_notices(notice)
	for label in [notice, warnings_label, calibration_label, scenario_label, scenario_message]:
		label.mouse_filter = Control.MOUSE_FILTER_IGNORE
		label.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
		label.add_theme_color_override("font_color", Color.WHITE)
		label.add_theme_color_override("font_shadow_color", Color.BLACK)
		label.add_theme_constant_override("shadow_offset_x", 1)
		label.add_theme_constant_override("shadow_offset_y", 1)
	warnings_label.add_theme_color_override("font_color", Color("ffd27a"))
	scenario_message.add_theme_color_override("font_color", SCENARIO_MESSAGE_COLOR)
	arrival_panel = ArrivalPanel.new()
	overlay.add_child(arrival_panel)
	arrival_panel.restart_requested.connect(func(): restart_requested.emit(current_course))
	arrival_panel.map_requested.connect(map_requested.emit)
	arrival_panel.menu_requested.connect(menu_requested.emit)

## 셔틀 운행 코스에서만 완료된 물리 틱을 기준으로 승하차 정차를 센다.
func _physics_process(_delta: float) -> void:
	if park_stops != null and current_course == YEOSU_SHUTTLE_COURSE and failure.is_empty():
		park_stops.advance(vehicle.position, vehicle.call("speed_mps"), vehicle.call("tick_count"))

## 읽기 함수만 호출해 주행 상태를 표시한다.
func _process(_delta: float) -> void:
	if not failure.is_empty() or not is_instance_valid(vehicle):
		return
	if not bool(vehicle.call("is_ready")):
		_fail(str(vehicle.call("last_error")))
		return
	_apply_body_pose(vehicle.call("body_pose"))
	var emergency: bool = vehicle.call("emergency_active")
	var source := str(vehicle.call("input_source"))
	hud.text = "%5.1f km/h    기어 %s    시동 %s    비상 정지 %s\n입력 %s    접촉 %s    시점 %s" % [
		vehicle.call("speed_kmh"), vehicle.call("gear"), "켜짐" if vehicle.call("engine_on") else "꺼짐",
		"작동" if emergency else "해제", INPUT_NAMES.get(source, source),
		"있음" if vehicle.call("in_contact") else "없음",
		"외부" if rig.external else VIEW_NAMES.get(rig.current_view, rig.current_view)]
	hud.text += "    이동 " + _movement(float(vehicle.call("speed_mps")))
	var pilot_line := autopilot_text(vehicle.call("autopilot_status"))
	if not pilot_line.is_empty():
		hud.text += "\n" + pilot_line
	hud.add_theme_color_override("font_color", Color("ff8a7a") if emergency else Color.WHITE)
	if rig.external:
		hud.text += "\n" + EXTERIOR_NOTICE
	elif rig.current_view != "front":
		hud.text += "\n" + SIDE_VIEW_NOTICE

	var lane := ""
	if park_lanes != null:
		lane = park_lanes.usage_at(vehicle.position, on_road(vehicle.position))
	elif not road_cells.is_empty() and not on_road(vehicle.position):
		lane = "outside"
	if lane == "pedestrian":
		hud.text += "\n" + WALK_NOTICE
	elif lane == "outside":
		hud.text += "\n" + OFF_ROAD_NOTICE
	var impact_line := _impact_line(vehicle.call("last_impact"), int(vehicle.call("tick_count")))
	if not impact_line.is_empty():
		hud.text += "\n" + impact_line
	if Time.get_ticks_msec() < command_notice_until:
		hud.text += "\n" + command_notice
	if calibration_box.visible:
		calibration_label.text = CALIBRATION_TITLE + "\n" + "\n".join(vehicle.call("calibration_lines"))
	if scenario_box.visible:
		_update_scenario(vehicle.call("scenario_status"))
	if not is_preview and (scenario_box.visible or current_course.begins_with("map:")):
		_update_hazards(vehicle.call("scenario_hazards"))

	_refresh_dashboard(lane)

## Rust 상태만 읽어 계기판을 갱신하며 물리 상태는 변경하지 않는다.
func _refresh_dashboard(lane := "") -> void:
	if not is_instance_valid(dashboard):
		return
	var metrics: Dictionary = vehicle.call("evaluation_metrics") if not is_preview else {"active": false}
	var alerts := PackedStringArray()
	if not pedestrian_alert.is_empty():
		alerts.append(pedestrian_alert)
	if bool(vehicle.call("emergency_active")):
		alerts.append("비상 정지 작동 · Backspace로 해제")
	if lane == "pedestrian":
		alerts.append(WALK_NOTICE)
	elif lane == "outside":
		alerts.append(OFF_ROAD_NOTICE)
	var impact := _impact_line(vehicle.call("last_impact"), int(vehicle.call("tick_count")))
	if not impact.is_empty():
		alerts.append(impact)
	if Time.get_ticks_msec() < command_notice_until:
		alerts.append(command_notice)
	dashboard.update_state(float(vehicle.call("speed_kmh")), str(vehicle.call("gear")),
		hud.text, metrics, float(vehicle.call("tick_count")) / 64.0, {
			"engine_on": bool(vehicle.call("engine_on")),
			"view": ("자율 주행 · " if bool((vehicle.call("autopilot_status") as Dictionary).get("engaged", false)) else "") + ("탑다운" if rig.external else VIEW_NAMES.get(rig.current_view, "전방")) + (" · 셔틀차로" if lane == "shuttle" else ""),
			"alert": "\n".join(alerts),
		})
	dashboard.update_vehicle(vehicle.position, vehicle.rotation.y)
	if park_stops != null and current_course == YEOSU_SHUTTLE_COURSE:
		dashboard.route_hint.text = park_stops.hint(vehicle.position, dashboard.minimap.cross_track_m)
		dashboard.route_hint.visible = true
	if is_instance_valid(route_overlay):
		route_overlay.update_progress(dashboard.minimap.progress_m)

## 차체 움직임(`SimVehicle.body_pose`, 계약 v1.9)으로 차체를 기울이고, 입석 카메라는 `body_follow`만큼 따라가게 한다.
func _apply_body_pose(pose: Dictionary) -> void:
	visual.set_body_pose(pose)
	camera_mount.transform = Transform3D.IDENTITY if rig.external else Visual.pose_transform(pose, body_follow)

## 마지막 충돌 사전(`SimVehicle.last_impact`, 계약 v1.8)으로 충격 크기 줄을 만든다.
## 충돌이 없거나 [constant IMPACT_SHOW_TICKS]보다 오래됐으면 빈 문자열.
func _impact_line(impact: Dictionary, tick: int) -> String:
	if impact.is_empty() or tick - int(impact.get("tick", 0)) >= IMPACT_SHOW_TICKS:
		return ""
	return IMPACT_TEXT % [float(impact.get("delta_v_mps", 0.0)), float(impact.get("impulse_ns", 0.0)) / 1000.0]

## 시나리오 상태 사전(`SimVehicle.scenario_status`)으로 안내 상자 글자·메시지·버튼 사용 가능 여부를 갱신한다.
func _update_scenario(status: Dictionary) -> void:
	var phase := str(status.get("phase", ""))
	var lines := PackedStringArray()
	lines.append("시나리오 · %s    [%s]" % [status.get("title", ""), status.get("phase_text", "")])
	if phase == "briefing" and not str(status.get("briefing", "")).is_empty():
		lines.append(str(status.briefing))
	var step_count := int(status.get("step_count", 0))
	var step_index := int(status.get("step_index", 0))
	if step_index < step_count:
		lines.append("단계 %d/%d · %s" % [step_index + 1, step_count, status.get("guide", "")])
	else:
		lines.append("단계 %d/%d 완료" % [step_count, step_count])
	var time_text := "경과 %.1f 초" % float(status.get("elapsed_s", 0.0))
	if float(status.get("time_limit_s", -1.0)) >= 0.0:
		time_text += " / 제한 %.0f 초" % float(status.time_limit_s)
	var collision_text := "충돌 %d회" % int(status.get("collisions", 0))
	if int(status.get("max_collisions", -1)) >= 0:
		collision_text += " / 허용 %d회" % int(status.max_collisions)
	if float(status.get("max_impact_delta_v_mps", 0.0)) > 0.0:
		collision_text += " · 최대 속도 변화 %.1f m/s" % float(status.max_impact_delta_v_mps)
	lines.append(time_text + "    " + collision_text)
	if phase == "finished":
		lines.append_array(status.get("result_lines", PackedStringArray()))
	lines.append(SCENARIO_HELP.get(phase, ""))
	scenario_label.text = "\n".join(lines)
	scenario_message.text = str(status.get("message", ""))
	scenario_message.visible = not scenario_message.text.is_empty()
	scenario_buttons["go"].disabled = phase != "briefing" and phase != "paused"
	scenario_buttons["pause"].disabled = phase != "running"
	scenario_buttons["end"].disabled = phase == "finished"

## 보행자가 실제로 걸은 거리로 팔다리를 움직인다. 일시정지 중에는 자세도 그대로다.
func _update_hazards(hazards: Array) -> void:
	var seen := {}
	pedestrian_alert = ""
	for hazard: Dictionary in hazards:
		var id := str(hazard.get("id", ""))
		seen[id] = true
		if not hazard_nodes.has(id):
			hazard_nodes[id] = _make_hazard(hazard.get("size", Vector3(0.6, 1.7, 0.6)), _pedestrian_styles.get(id, "training"))
			scene_content.add_child(hazard_nodes[id])
		var node: Node3D = hazard_nodes[id]
		node.position = hazard.get("position", Vector3.ZERO)
		node.rotation = Vector3(0.0, float(hazard.get("heading_rad", 0.0)), 0.0)
		var reaction := str(hazard.get("reaction", ""))
		if reaction == "hit":
			pedestrian_alert = "보행자 충돌 · 즉시 정차하세요"
		elif reaction == "near" and pedestrian_alert.is_empty():
			pedestrian_alert = "보행자 근접 · 감속하고 거리를 확보하세요"
		_pose_pedestrian(node, hazard, reaction)
		node.visible = true
	for id in hazard_nodes:
		if not seen.has(id):
			hazard_nodes[id].visible = false

## 접근하면 차량 쪽을 보며 두 팔을 들고, 충돌하면 몸을 낮춰 웅크린다.
func _pose_pedestrian(node: Node3D, hazard: Dictionary, reaction: String) -> void:
	var weight := float(hazard.get("reaction_weight", 0.0))
	var hit := weight if reaction == "hit" else 0.0
	var near := weight if reaction == "near" else 0.0
	var size: Vector3 = hazard.get("size", Vector3(0.6, 1.7, 0.6))
	if near > 0.0:
		var toward := vehicle.position - node.position
		node.rotation.y = lerp_angle(node.rotation.y, atan2(-toward.x, -toward.z), near)
	var swing := 0.52 * sin(float(hazard.stride_m) * TAU / 1.35) * (1.0 - hit)
	var fold := hit * 1.12
	node.position.y -= size.y * 0.45 * (1.0 - cos(fold))
	node.get_node("LeftLeg").rotation.x = fold + swing
	node.get_node("RightLeg").rotation.x = fold - swing
	var lean := 0.19 * near - 0.72 * hit
	var hip := Vector3.UP * size.y * 0.45
	for part in ["Torso", "Head", "LeftArm", "RightArm"]:
		var joint := node.get_node(part) as Node3D
		var rest: Vector3 = joint.get_meta("rest")
		joint.position = hip + (rest - hip).rotated(Vector3.RIGHT, lean)
		joint.rotation.x = lean
	var raise := 2.1 * near + 0.75 * hit
	node.get_node("LeftArm").rotation.x = raise - swing * (1.0 - near)
	node.get_node("RightArm").rotation.x = raise + swing * (1.0 - near)

## 시작 위치 주변 건물의 용도와 고정 식별자로 복장을 고른다. 걷는 중에는 교체하지 않는다.
static func _pedestrian_style(person: Dictionary, buildings: Array) -> String:
	var position: Vector3 = person.position
	var choice := str(person.id).hash() % 4
	var fallback: String = ["casual", "cap", "backpack", "coat"][choice]
	var style := fallback
	var nearest := 40.0 * 40.0
	for building: Dictionary in buildings:
		for point: Vector3 in building.footprint:
			var distance := Vector2(point.x - position.x, point.z - position.z).length_squared()
			if distance < nearest:
				nearest = distance
				match building.get("facade", ""):
					"school": style = "backpack" if choice != 0 else "casual"
					"industrial": style = "work" if choice != 0 else "cap"
					"commercial": style = "coat" if choice < 2 else "casual"
					_: style = fallback
	return style

## 보행자 충돌 범위 안에 머리·상의와 어깨·골반에서 회전하는 팔다리를 배치한다.
static func _make_hazard(size: Vector3, style := "training") -> Node3D:
	var root := Node3D.new()
	root.name = "Hazard"
	var material := StandardMaterial3D.new()
	material.albedo_color = {
		"casual": Color("528278"), "cap": Color("a54b42"), "backpack": Color("416497"),
		"coat": Color("947453"), "work": Color("ebbe38")
	}.get(style, HAZARD_COLOR)
	var head_d := size.y * 0.17
	var body := MeshInstance3D.new()
	body.name = "Torso"
	var box := BoxMesh.new()
	box.size = Vector3(size.x * 0.65, size.y * 0.39, size.z * 0.48)
	body.mesh = box
	body.material_override = material
	body.position.y = size.y * 0.64
	root.add_child(body)
	var head := MeshInstance3D.new()
	head.name = "Head"
	var sphere := SphereMesh.new()
	sphere.radius = head_d / 2.0
	sphere.height = head_d
	head.mesh = sphere
	head.material_override = CourseMesh.material(Color("c98e69"))
	head.position.y = size.y - head_d / 2.0
	root.add_child(head)
	if style == "backpack":
		_accessory(body, "Backpack", size * Vector3(0.5, 0.27, 0.2), Vector3(0, 0, size.z * 0.32), Color("a96639"))
	elif style == "coat":
		_accessory(body, "Coat", size * Vector3(0.72, 0.17, 0.53), Vector3(0, -size.y * 0.18, 0), material.albedo_color)
	elif style == "cap" or style == "work":
		var color := Color("e9ae26") if style == "work" else Color("293958")
		_accessory(head, "Brim", Vector3(1.1, 0.09, 1.12) * head_d, Vector3(0, 0.16, -0.12) * head_d, color)
		_accessory(head, "Crown", Vector3(0.91, 0.3, 0.9) * head_d, Vector3.UP * head_d * 0.35, color)
		if style == "work":
			_accessory(body, "Vest", size * Vector3(0.66, 0.05, 0.5), Vector3.ZERO, Color("e1e4d5"))
	var trousers := CourseMesh.material(Color("394a65"))
	for side in [-1, 1]:
		var prefix := "Left" if side < 0 else "Right"
		_add_limb(root, prefix + "Leg", Vector3(side * size.x * 0.18, size.y * 0.45, 0), Vector3(size.x * 0.27, size.y * 0.45, size.z * 0.35), trousers)
		_add_limb(root, prefix + "Arm", Vector3(side * size.x * 0.42, size.y * 0.8, 0), Vector3(size.x * 0.16, size.y * 0.34, size.z * 0.24), material)
	for part in ["Torso", "Head", "LeftArm", "RightArm"]:
		var joint := root.get_node(part) as Node3D
		joint.set_meta("rest", joint.position)
	return root

## 옷과 소품을 해당 관절에 붙여 근접·충돌 동작도 같은 자세로 따라가게 한다.
static func _accessory(parent: Node3D, label: String, size: Vector3, offset: Vector3, color: Color) -> void:
	var piece := MeshInstance3D.new()
	var box := BoxMesh.new()
	box.size = size
	piece.name = label
	piece.mesh = box
	piece.position = offset
	piece.material_override = CourseMesh.material(color)
	parent.add_child(piece)

## 관절을 기준으로 아래로 뻗은 팔 또는 다리를 하나 만든다.
static func _add_limb(parent: Node3D, limb_name: String, joint: Vector3, dimensions: Vector3, paint: Material) -> void:
	var pivot := Node3D.new()
	pivot.name = limb_name
	parent.add_child(pivot)
	pivot.position = joint
	var part := MeshInstance3D.new()
	var shape := BoxMesh.new()
	shape.size = dimensions
	part.mesh = shape
	part.material_override = paint
	part.position.y = -dimensions.y * 0.5
	pivot.add_child(part)

## 시나리오 차량이 준비됐는지 반환한다.
func _has_scenario() -> bool:
	if is_preview or not is_instance_valid(vehicle) or not bool(vehicle.call("is_ready")):
		return false
	return bool((vehicle.call("scenario_status") as Dictionary).get("active", false))

## 화면 동작 이름(`go`, `pause`, `restart`, `end`)을 시나리오 조작으로 보낸다. `go`는 시작 전이면 시작, 일시정지면 계속이다.
## 지금 단계에서 받을 수 없는 조작이면 Rust가 거부하고 아무것도 바뀌지 않는다.
func _scenario_action(action: String) -> void:
	if not failure.is_empty() or not _has_scenario():
		return
	if action == "go":
		var phase := str((vehicle.call("scenario_status") as Dictionary).get("phase", ""))
		action = "start" if phase == "briefing" else "resume"
	vehicle.call("scenario_control", action)

## 부호 있는 속도(m/s)를 이동 방향 이름으로 바꾼다. 정지 판정 문턱은 표시용이다.
static func _movement(speed_mps: float) -> String:
	if absf(speed_mps) < MOVING_THRESHOLD_MPS:
		return "정지"
	return "전진" if speed_mps > 0.0 else "후진"

## 경로 코스 목표 도달 신호(`SimVehicle.goal_reached`)를 받아 조작 입력을 끊고 제동해 세운 뒤 결과 창을 띄운다. 교육 시나리오는 자체 결과를 쓴다.
func _on_goal_reached(elapsed_s: float, avg_cte_m: float, max_cte_m: float, impacts: int) -> void:
	if _has_scenario() or not is_instance_valid(arrival_panel):
		return
	var metrics: Dictionary = vehicle.call("evaluation_metrics")
	# 운전자 입력 대신 최대 제동을 넣어 차량을 자연스럽게 세운다(다시 주행하면 새 세션이라 입력이 돌아온다).
	vehicle.set("read_input", false)
	vehicle.call("set_manual_input", 0.0, 1.0, 0.0)
	arrival_panel.show_result({
		"elapsed_s": elapsed_s,
		"distance_m": float(metrics.get("distance_m", 0.0)),
		"avg_cte_m": avg_cte_m,
		"max_cte_m": max_cte_m,
		"impacts": impacts,
	})
	if park_stops != null and current_course == YEOSU_SHUTTLE_COURSE:
		arrival_panel.lines.text += "\n중간 정류장 정차 %d / 2" % park_stops.served
	if autopilot_used:
		arrival_panel.lines.text += "\n" + release_summary(vehicle.call("autopilot_releases"))

## 시나리오·노면 안내 전환과 미리보기 키를 처리한다. 주행 입력은 만들지 않는다.
func _unhandled_key_input(event: InputEvent) -> void:
	if not failure.is_empty() or not event is InputEventKey or not event.pressed or event.echo:
		return
	if event.physical_keycode in SCENARIO_KEYS and _has_scenario():
		_scenario_action(SCENARIO_KEYS[event.physical_keycode])
		get_viewport().set_input_as_handled()
		return
	if event.physical_keycode == KEY_O and not is_preview and not _has_scenario():
		toggle_autopilot()
		get_viewport().set_input_as_handled()
		return
	if event.physical_keycode == KEY_G and is_instance_valid(route_overlay) and route_overlay.has_route() and not _has_scenario():
		route_overlay.visible = not route_overlay.visible
		route_overlay.update_progress(dashboard.minimap.progress_m)
		get_viewport().set_input_as_handled()
		return
	if not is_preview:
		return
	var directions := {KEY_1: "front", KEY_2: "rear", KEY_3: "left", KEY_4: "right"}
	if event.physical_keycode in directions:
		rig.apply_view(directions[event.physical_keycode])
	elif event.physical_keycode == KEY_C:
		rig.set_external(not rig.external)

## 코스 실패 후 주행을 멈추고 오류만 표시한다.
func _fail(message: String) -> void:
	if message.is_empty():
		message = "차량을 준비하지 못했습니다(사유 없음)."
	failure = message
	# 초기화 실패 때 트리에 붙지 않은 카메라 받침도 해제한다.
	if is_instance_valid(camera_mount) and camera_mount.get_parent() == null:
		camera_mount.free()
	if is_instance_valid(vehicle):
		vehicle.set_physics_process(false)
		vehicle.hide()
	if is_instance_valid(scene_content):
		scene_content.hide()
	hud.text = "코스를 열 수 없습니다\n" + message
	if is_instance_valid(dashboard):
		dashboard.show_failure(hud.text)
	notice.text = "상단 메뉴로 돌아가세요."
	warnings_label.hide()
	dismiss.hide()
	calibration_box.hide()
	scenario_box.hide()
## 반투명 어두운 배경 상자를 만든다(HUD·안내 글자가 하늘·노면 위에서도 읽히게).
func _backdrop() -> PanelContainer:
	var box := PanelContainer.new()
	var style := StyleBoxFlat.new()
	style.bg_color = Color(0, 0, 0, 0.45)
	style.set_corner_radius_all(6)
	style.set_content_margin_all(10)
	box.add_theme_stylebox_override("panel", style)
	box.mouse_filter = Control.MOUSE_FILTER_IGNORE
	return box

## 경고 문구와 닫기 버튼을 함께 숨긴다.
func _dismiss_warnings() -> void:
	warnings_label.hide()
	dismiss.hide()
## 자율 주행을 켜거나 끈다. 거부되면 사유를 잠시 보인다.
func toggle_autopilot() -> void:
	var status: Dictionary = vehicle.call("autopilot_status")
	var refusal := str(vehicle.call("set_autopilot", not bool(status.get("engaged", false))))
	if not refusal.is_empty():
		_show_notice("자율 주행 불가: " + str(AUTOPILOT_REFUSALS.get(refusal, refusal)))

## 자율 주행 켜짐·꺼짐 시그널을 받아 알린다. 운전자 개입으로 꺼지면 사유를 경고로 보인다.
func _on_autopilot_changed(engaged: bool, reason: String) -> void:
	if engaged:
		autopilot_used = true
		_show_notice("자율 주행 시작 · 제동·조향·가속 입력이나 O 키로 넘겨받습니다")
	elif reason != "reset":
		_show_notice("자율 주행 해제 · " + str(AUTOPILOT_REASONS.get(reason, reason)) + " · 수동 운전 중")

## 셔틀 코스의 중간 정류장 노란 칸 중심(후륜축 정차 위치)을 자율 주행 정차 지점으로 넘긴다.
func _set_autopilot_stops() -> void:
	var bays := PackedVector3Array()
	for i in range(1, park_stops.get_child_count() - 1):
		bays.append(park_stops.get_child(i).to_global(Vector3(1.5, 0, 0)))
	vehicle.call("set_autopilot_stops", bays)

## 자율 주행 상태 사전을 HUD 한 줄로 바꾼다. 쓸 수 없는 코스면 빈 문자열.
static func autopilot_text(status: Dictionary) -> String:
	if not bool(status.get("available", false)):
		return ""
	if not bool(status.get("engaged", false)):
		return "자율 주행 꺼짐 · O 키로 켜기"
	var name := str(AUTOPILOT_STATUS.get(str(status.status), status.status))
	if str(status.status) == "dwelling":
		name += " %.1f초" % float(status.dwell_s)
	return "자율 주행 중 · %s · 정류장 %d / %d" % [name, int(status.stops_served), int(status.stop_count)]

## 해제 기록을 도착 결과 한 줄로 요약한다.
static func release_summary(releases: Array) -> String:
	if releases.is_empty():
		return "자율 주행 해제 없음"
	var counts := {}
	for release: Dictionary in releases:
		var name := str(AUTOPILOT_REASONS.get(str(release.reason), release.reason))
		counts[name] = int(counts.get(name, 0)) + 1
	var parts := PackedStringArray()
	for name in counts:
		parts.append("%s %d" % [name, counts[name]])
	return "자율 주행 해제 %d회 (%s)" % [releases.size(), ", ".join(parts)]

## 안내 문구를 4초 동안 HUD와 계기판 경고에 보인다.
func _show_notice(message: String) -> void:
	command_notice = message
	command_notice_until = Time.get_ticks_msec() + 4000
	if is_instance_valid(dashboard):
		dashboard.show_alert(command_notice)

## 명령 거부 사유를 잠시 표시하며 상태 처리는 Rust에 맡긴다.
func _command_rejected(command: String, _source: String, reason: String) -> void:
	command_notice = "%s: %s" % [command, reason]
	command_notice_until = Time.get_ticks_msec() + 4000
	if is_instance_valid(dashboard):
		dashboard.show_alert(command_notice)
