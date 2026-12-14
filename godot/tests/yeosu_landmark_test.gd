extends SceneTree
const Drive = preload("res://presentation/drive_screen.gd")

## 정합된 여수 배경을 주행 화면으로 연다.
func _initialize() -> void:
	call_deferred("_run")

## 기존 저층 캐노피 대체와 디지털 갤러리 치수, 여섯 통로의 통행 여유를 확인한다.
func _run() -> void:
	var drive := Drive.new()
	root.add_child(drive)
	drive.start(Drive.CONVENTION_PREFIX + "central-gallery.toml")
	var bg := drive.scene_content.get_node("YeosuBackground")
	var model := bg.get_node_or_null("YeosuConvention") as Node3D
	if not model or not model.has_node("DigitalGallery"):
		printerr("랜드마크가 생성되지 않음")
		quit(1)
		return
	var screen := model.get_node("DigitalGallery") as MeshInstance3D
	var ok: bool = not bg.get_node("Convention_Gallery_Canopy").visible
	ok = ok and screen.get_aabb().size.is_equal_approx(Vector3(30.7, 0.45, 218))
	ok = ok and screen.position.y + screen.get_aabb().position.y >= 22.0
	var obstacles: Array[PackedVector2Array] = []
	for node: MeshInstance3D in bg.find_children("*", "MeshInstance3D", true, false):
		if node.get_parent() != model and node.name != "yeosu_osm_buildings":
			continue
		var vertices := node.mesh.get_faces()
		for i in range(0, vertices.size(), 3):
			var a := node.to_global(vertices[i])
			var b := node.to_global(vertices[i + 1])
			var c := node.to_global(vertices[i + 2])
			if minf(a.y, minf(b.y, c.y)) < 3.5:
				obstacles.append(PackedVector2Array([Vector2(a.x, a.z), Vector2(b.x, b.z), Vector2(c.x, c.z)]))
	for key in Drive.CONVENTION_COURSES:
		var data := SimCourse.build(Drive.CONVENTION_PREFIX + key + ".toml")
		ok = ok and _clear(data, obstacles)
	for arg in OS.get_cmdline_user_args():
		if arg.begins_with("--capture="):
			ok = await _capture(drive, model, arg.trim_prefix("--capture=")) and ok
	print("YEOSU LANDMARK ", ok)
	drive.free()
	quit(0 if ok else 1)

## 각 도로 중심과 좌우 가장자리가 지상 벽면을 가로지르는지 검사한다.
func _clear(data: Dictionary, obstacles: Array[PackedVector2Array]) -> bool:
	for strip in data.strips:
		if strip.kind != "road":
			continue
		for i in range(1, strip.left.size()):
			for t in [0.0, 0.5, 1.0]:
				var a: Vector3 = strip.left[i - 1].lerp(strip.right[i - 1], t)
				var b: Vector3 = strip.left[i].lerp(strip.right[i], t)
				for triangle in obstacles:
					for j in 3:
						var point = Geometry2D.segment_intersects_segment(Vector2(a.x, a.z), Vector2(b.x, b.z), triangle[j], triangle[(j + 1) % 3])
						if point != null:
							printerr("도로 침범: ", data.name, " ", point)
							return false
	return true

## 조감도와 주행 높이에서 보이는 갤러리 및 컨벤션센터를 출력한다.
func _capture(drive: Node, model: Node3D, dir: String) -> bool:
	for layer in drive.find_children("*", "CanvasLayer", true, false):
		layer.visible = false
	var camera := Camera3D.new()
	model.add_child(camera)
	camera.current = true
	camera.fov = 55
	for view in [["overview", Vector3(182, 168, 255), Vector3(0, 0, 0)],
			["gallery", Vector3(0, 1.65, 136), Vector3(0, 8, 65)],
			["hall", Vector3(112, 4, 170), Vector3(92, 8, 130)]]:
		camera.position = view[1]
		camera.look_at(model.to_global(view[2]))
		for frame in 5:
			await RenderingServer.frame_post_draw
		if root.get_texture().get_image().save_png(dir.path_join(view[0] + ".png")) != OK:
			return false
	return true
