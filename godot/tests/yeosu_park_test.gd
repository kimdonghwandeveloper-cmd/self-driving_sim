extends SceneTree
const Drive = preload("res://presentation/drive_screen.gd")

## 메뉴와 차량을 실제 주행 화면으로 연결한다.
func _initialize() -> void:
	call_deferred("_run")

## 통합 코스를 메뉴에서 선택하고 배경·주행망·차량 출발을 검사한다.
func _run() -> void:
	var app := preload("res://main.tscn").instantiate()
	root.add_child(app)
	await process_frame
	var index: int = app.screen.course_names.find(Drive.YEOSU_PARK_COURSE)
	if index < 0:
		printerr("여수 통합 코스 미등록")
		quit(1)
		return
	app.screen.courses.select(index)
	app.screen._open_course()
	var drive: Drive = app.screen
	if not drive.failure.is_empty() or not drive.fallback_notice.is_empty():
		printerr(drive.failure, drive.fallback_notice)
		quit(1)
		return
	var bg := drive.scene_content.get_node("YeosuBackground")
	var ok := true
	for key in ["YeosuConvention/InternationalPavilion", "Memorial", "WeatherMuseum", "AquaWest",
			"ThemeHall", "Venezia", "UTopMarina", "SonoCalm", "ThemeFins", "HarbourRails",
			"SonoEntrance", "StreetFurniture", "SouthPaint", "ExpoSquare", "AquaSquare", "HotelCourt",
			"PortApron", "AquaRibbon", "MemorialCrown", "SonoPodium", "PierParking", "BridgeCables",
			"HotelCrossings", "CrossingSigns",
			"ConventionCourt", "PebbleBeach", "FerryPier", "BigOStage", "SuniPromenade", "AquariumShade",
			"AirportBusBay", "TrafficIslands", "ExpoGarden", "SonoAnnex", "SonoArcade", "CoastGuard", "PortJetty"]:
		if not bg.has_node(key):
			printerr("누락 건물: ", key)
			ok = false
	var vehicle: Node3D = drive.vehicle
	vehicle.set("read_input", false)
	var start := vehicle.position
	ok = _connected(drive, start) and ok
	ok = _check_lanes(drive) and ok
	ok = _clear_buildings(drive, bg) and ok
	ok = ok and not drive.on_road(Vector3(-56, 0, -229)) and not drive.on_road(Vector3(-250, 0, 600))
	# 광장 한가운데, 회전교차로 중앙 화단, 호텔 별관은 노면이 아니다.
	for point in [Vector2(-103, 124), Vector2(325, 915), Vector2(441.5, 962.6), Vector2(464, 1023)]:
		if drive.on_road(Vector3(point.x, 0, point.y)):
			printerr("보행·시설 구역에 남은 노면: ", point)
			ok = false
	vehicle.call("send_command", "engine_toggle")
	vehicle.call("send_command", "gear_drive")
	vehicle.call("set_manual_input", 0.4, 0.0, 0.0)
	for tick in 192:
		await physics_frame
	ok = ok and vehicle.position.distance_to(start) > 1.0 and not vehicle.call("in_contact")
	for arg in OS.get_cmdline_user_args():
		if arg.begins_with("--capture="):
			ok = await _capture(drive, arg.trim_prefix("--capture=")) and ok
	print("YEOSU PARK ", ok)
	app.free()
	quit(0 if ok else 1)

## 2 m 간격의 실제 노면을 탐색해 국제관에서 주요 시설과 남측 셔틀 회차로까지 연결되는지 확인한다.
func _connected(drive: Drive, start: Vector3) -> bool:
	var pending := [Vector2i(roundi(start.x / 2), roundi(start.z / 2))]
	var visited := {}
	var targets := [Vector2i(-66, 120), Vector2i(-162, 474),
		Vector2i(-134, 514), Vector2i(180, 594), Vector2i(104, 684), Vector2i(302, 830),
		Vector2i(508, 966), Vector2i(598, 900), Vector2i(436, 1002), Vector2i(546, 1070)]
	while not pending.is_empty():
		var cell: Vector2i = pending.pop_back()
		if visited.has(cell):
			continue
		visited[cell] = true
		var p := cell * 2
		if not drive.on_road(Vector3(p.x, 0, p.y)):
			continue
		targets.erase(p)
		for direction in [Vector2i.RIGHT, Vector2i.LEFT, Vector2i.UP, Vector2i.DOWN]:
			pending.push_back(cell + direction)
	if not targets.is_empty():
		printerr("연결되지 않은 지점: ", targets)
	# 보행로 분리 후 외딴 주행 구간이 남지 않도록 모든 차도에 연결 표본이 있는지 확인한다.
	var data: Dictionary = JSON.parse_string(FileAccess.get_file_as_string(Drive.YeosuLanes.PATH))
	for line in data.lines:
		if line.get("usage", "road") == "pedestrian":
			continue
		var reached := false
		for point in line.points:
			var cell := Vector2i(roundi(point[0] / 2), roundi(point[1] / 2))
			if visited.has(cell) and drive.on_road(Vector3(cell.x * 2, 0, cell.y * 2)):
				reached = true
				break
		if not reached:
			printerr("고립된 차도: ", line.points[0])
			return false
	return targets.is_empty()

## 보행교·갤러리·공원과 셔틀 본선·회차부, 호텔 진입로가 서로 다른 판정을 쓰는지 검사한다.
func _check_lanes(drive: Drive) -> bool:
	var lanes := drive.park_lanes
	if lanes == null:
		return false
	for key in ["pedestrian", "shuttle"]:
		var node := lanes.get_node_or_null(key) as MeshInstance3D
		if not node or not node.mesh or node.mesh.get_surface_count() != 1:
			return false
	var cases := {
		"pedestrian": [Vector2(-185, -10), Vector2(2, 179), Vector2(66, 226), Vector2(-104, 413),
			Vector2(189, 497), Vector2(77, 591), Vector2(324, 960), Vector2(481, 965)],
		"shuttle": [Vector2(104, 684), Vector2(220, 762), Vector2(403, 844), Vector2(508, 966)],
		"road": [Vector2(-280, 158), Vector2(180, 594), Vector2(392, 958), Vector2(598, 900)],
		"outside": [Vector2(-56, -229), Vector2(0, 300)],
	}
	for kind in cases:
		for p: Vector2 in cases[kind]:
			var point := Vector3(p.x, 0, p.y)
			var actual := lanes.usage_at(point, drive.on_road(point))
			if actual != kind:
				printerr("통행 구분 불일치: ", p, " ", actual, " != ", kind)
				return false
	# 보도블록 구역은 차도 지나갈 수 있어 경고가 없어야 한다.
	drive._refresh_dashboard("pedestrian")
	if not drive.dashboard.alert.text.is_empty():
		return false
	drive._refresh_dashboard("shuttle")
	return drive.dashboard.alert.text.is_empty() and drive.dashboard.state.text.contains("셔틀차로")

## 지상 건물 벽의 아래 모서리를 1 m 간격으로 표본화해 노면을 침범하지 않는지 확인한다.
func _clear_buildings(drive: Drive, bg: Node) -> bool:
	for node: MeshInstance3D in bg.find_children("*", "MeshInstance3D", true, false):
		# 노면·광장·교량 바닥·차선처럼 윗면이 지면과 같은 표시는 장애물이 아니다.
		if (node.global_transform * node.get_aabb()).end.y < 0.1:
			continue
		var faces := node.mesh.get_faces()
		for i in range(0, faces.size(), 3):
			for j in 3:
				var a := node.to_global(faces[i + j])
				var b := node.to_global(faces[i + (j + 1) % 3])
				if maxf(a.y, b.y) > 2.0:
					continue
				var steps := maxi(1, ceili(a.distance_to(b)))
				for k in steps:
					var point := a.lerp(b, float(k) / steps)
					if drive.on_road(point):
						printerr("건물의 도로 침범: ", node.name, " ", point)
						return false
	return true

## 전체 범위와 남측 호텔·해안 연결부를 실제 배경에서 촬영한다.
func _capture(drive: Drive, dir: String) -> bool:
	for layer in root.find_children("*", "CanvasLayer", true, false):
		layer.visible = false
	var camera := Camera3D.new()
	drive.add_child(camera)
	camera.current = true
	camera.far = 3500
	drive.get_world_3d().environment.fog_density = 0.00016
	camera.fov = 52
	for view in [["park", Vector3(-490, 760, 860), Vector3(60, 0, 450)],
			["stop", Vector3(-132, 5, 511), Vector3(-119, 1, 521)],
			["crossing", Vector3(-182, 4, 237), Vector3(-192, 0, 254)],
			["odong", Vector3(152, 10, 909), Vector3(191, 0, 939)],
			["coast", Vector3(330, 255, 735), Vector3(-54, 0, 348)],
			["south", Vector3(245, 164, 693), Vector3(430, 0, 930)],
			["bridge", Vector3(-41, 1.65, 147), Vector3(44, 8, 209)],
			["shuttle_lane", Vector3(137, 1.65, 693), Vector3(220, 0, 762)],
			["pedestrian_zone", Vector3(-35, 34, 107), Vector3(-18, 0, 172)],
			["theme", Vector3(54, 1.65, 247), Vector3(110, 8, 230)],
			["aqua", Vector3(-125, 1.65, 426), Vector3(-70, 13, 506)],
			["memorial", Vector3(-181, 1.65, 241), Vector3(-253, 15, 235)],
			["hotels", Vector3(97, 1.65, 673), Vector3(219, 35, 573)],
			["port", Vector3(385, 1.65, 911), Vector3(306, 21, 852)],
			["sono", Vector3(381, 1.65, 905), Vector3(485, 31, 917)]]:
		camera.position = view[1]
		camera.look_at(view[2])
		for frame in 5:
			await RenderingServer.frame_post_draw
		if root.get_texture().get_image().save_png(dir.path_join(view[0] + ".png")) != OK:
			return false
	# 첨부 지도와 같은 북쪽 위 정사영. 화면 배율과 평행 이동은 비교용 근사값이다.
	camera.projection = Camera3D.PROJECTION_ORTHOGONAL
	camera.rotation_degrees = Vector3(-90, 0, 0)
	drive.get_world_3d().environment.fog_enabled = false
	root.content_scale_mode = Window.CONTENT_SCALE_MODE_DISABLED
	for view in [["north", 1107, 980, 627, 335, 1.82], ["middle", 1159, 710, 506, -280, 1.46],
			["south_plan", 1341, 941, 239, -690, 1.46]]:
		root.size = Vector2i(view[1], view[2])
		camera.size = view[2] / view[5]
		camera.position = Vector3((view[1] * 0.5 - view[3]) / view[5], 900, (view[2] * 0.5 - view[4]) / view[5])
		for frame in 6:
			await RenderingServer.frame_post_draw
		if root.get_texture().get_image().save_png(dir.path_join(view[0] + ".png")) != OK:
			return false
	return true
