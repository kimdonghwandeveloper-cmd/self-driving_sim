extends SceneTree
## 배경을 교체한 뒤 실행해 Rust 물리용 지상 벽과 기둥의 선분을 다시 추출한다.

## 실제 자유 주행 장면의 건물과 정류장 모델을 준비한다.
func _initialize() -> void:
	call_deferred("_export")

## 수직 면에서 차체 높이와 겹치는 모서리의 지면 투영만 모은다.
func _export() -> void:
	var app := preload("res://main.tscn").instantiate()
	root.add_child(app)
	await process_frame
	var course := preload("res://presentation/drive_screen.gd").YEOSU_PARK_COURSE
	app.screen.courses.select(app.screen.course_names.find(course))
	app.screen._open_course()
	var drive = app.screen
	if not drive.failure.is_empty() or not drive.fallback_notice.is_empty():
		quit(1)
		return
	var edges := {}
	for group in [drive.scene_content.get_node("YeosuBackground"), drive.park_stops]:
		for node: MeshInstance3D in group.find_children("*", "MeshInstance3D", true, false):
			if not node.is_visible_in_tree() or (node.global_transform * node.get_aabb()).end.y < 0.45:
				continue
			var faces := node.mesh.get_faces()
			for i in range(0, faces.size(), 3):
				var a := node.to_global(faces[i])
				var b := node.to_global(faces[i + 1])
				var c := node.to_global(faces[i + 2])
				var normal := (b - a).cross(c - a).normalized()
				if absf(normal.y) > 0.05 or minf(a.y, minf(b.y, c.y)) > 2.0 or maxf(a.y, maxf(b.y, c.y)) < 0.45:
					continue
				var points := [Vector2(a.x, a.z), Vector2(b.x, b.z), Vector2(c.x, c.z)]
				points.sort()
				var p: Vector2 = points[0].snapped(Vector2.ONE * 0.01)
				var q: Vector2 = points[2].snapped(Vector2.ONE * 0.01)
				if p.distance_to(q) >= 0.03:
					edges[Vector4i(roundi(p.x*100), roundi(p.y*100), roundi(q.x*100), roundi(q.y*100))] = true
	var sorted := edges.keys()
	sorted.sort()
	var file := FileAccess.open("res://../assets/maps/yeosu/walls.json", FileAccess.WRITE)
	file.store_line("[")
	for i in sorted.size():
		var e: Vector4i = sorted[i]
		file.store_line("[%d,%d,%d,%d]%s" % [e.x, e.y, e.z, e.w, "," if i < sorted.size()-1 else ""])
	file.store_line("]")
	file.close()
	print("벽·시설물 선분 ", sorted.size())
	app.free()
	quit(0)
