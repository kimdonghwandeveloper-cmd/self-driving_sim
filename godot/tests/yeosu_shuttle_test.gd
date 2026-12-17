extends SceneTree
const Drive = preload("res://presentation/drive_screen.gd")

## 메뉴가 초기화된 다음 셔틀 편도 코스를 연다.
func _initialize() -> void:
	call_deferred("_run")

## 경로·보행자·정류장·도착 보고가 같은 장면 안에서 연결되는지 검사한다.
func _run() -> void:
	var app := preload("res://main.tscn").instantiate()
	root.add_child(app)
	await process_frame
	var index: int = app.screen.course_names.find(Drive.YEOSU_SHUTTLE_COURSE)
	if index < 0:
		printerr("셔틀 코스 누락")
		quit(1)
		return
	app.screen.courses.select(index)
	app.screen._open_course()
	var drive: Drive = app.screen
	if not drive.failure.is_empty() or not drive.fallback_notice.is_empty():
		printerr(drive.failure, drive.fallback_notice)
		quit(1)
		return
	var stops := drive.park_stops
	var vehicle := drive.vehicle
	var data: Dictionary = vehicle.call("course_data")
	var people: Array = vehicle.call("scenario_hazards")
	var ok := drive.route_overlay.has_route() and bool(vehicle.call("evaluation_metrics").active)
	ok = ok and data.route.distances_m[-1] > 1300 and stops.get_child_count() == 4
	for p in data.route.points:
		if not drive.on_road(p):
			printerr("노면 밖 안내점 ", p)
			ok = false
	for person in people:
		if drive.on_road(person.position):
			printerr("차도 위 보행자 ", person.position)
			ok = false
	for tick in 10:
		await physics_frame
	var after: Array = vehicle.call("scenario_hazards")
	ok = ok and not people.is_empty() and people[0].position != after[0].position
	stops.reset()
	for i in [1, 2]:
		var pos: Vector3 = stops.get_child(i).to_global(Vector3(1.5, 0, 0))
		for tick in 128:
			stops.advance(stops.get_child(i).position, 0.0, tick + 256 * i)
		ok = ok and stops.served == i - 1
		ok = ok and drive.on_road(pos)
		for tick in 128:
			stops.advance(pos, 0.0, tick + 256 * i + 128)
			stops.advance(pos, 0.0, tick + 256 * i + 128)
			if tick == 126:
				ok = ok and stops.served == i - 1
		ok = ok and stops.served == i
	vehicle.emit_signal("goal_reached", 420.0, 0.2, 0.5, 0)
	await process_frame
	ok = ok and drive.arrival_panel.lines.text.contains("2 / 2")
	ok = ok and not drive.arrival_panel.map_button.visible
	vehicle.emit_signal("course_reset")
	ok = ok and stops.served == 0
	print("YEOSU SHUTTLE ", ok, " 보행자 ", people.size(), " 길이 ", data.route.distances_m[-1])
	app.free()
	quit(0 if ok else 1)
