extends SceneTree
const Drive = preload("res://presentation/drive_screen.gd")
## 2012-05-03 거리뷰 좌표를 코스 원점에 투영한 뒤 국제관 로컬 좌표로 변환한 지점.
const ENTRY := Vector3(3.425, 1.65, 133.374)
const BRIDGE := Vector3(3.616, 1.65, 103.858)
const INSIDE := Vector3(3.814, 1.65, 74.337)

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
	if not model or not model.has_node("InternationalPavilion/DigitalGallery"):
		printerr("랜드마크가 생성되지 않음")
		quit(1)
		return
	var pavilion := model.get_node("InternationalPavilion") as Node3D
	var screen := pavilion.get_node("DigitalGallery") as MeshInstance3D
	var canopy := pavilion.get_node("ArchedCanopy") as MeshInstance3D
	var bridge := pavilion.get_node("SouthBridge") as MeshInstance3D
	var ok: bool = not bg.get_node("Convention_Gallery_Canopy").visible
	var bounds := screen.transform * screen.get_aabb()
	ok = ok and is_equal_approx(bounds.size.x, 30.7) and is_equal_approx(bounds.size.z, 218)
	ok = ok and bounds.position.y >= 22.0 and bounds.size.y > 1.0
	ok = ok and canopy.get_aabb().size.z == 225.0 and canopy.get_aabb().size.x == 40.0
	ok = ok and ENTRY.z > bounds.end.z and INSIDE.z < bounds.end.z
	ok = ok and absf((bridge.transform * bridge.get_aabb()).get_center().z - BRIDGE.z) < 0.1
	ok = ok and pavilion.has_node("Escalators") and screen.material_override is ShaderMaterial
	for letter in ["A", "B", "C", "D"]:
		ok = ok and pavilion.has_node("International_" + letter)
	var obstacles: Array[PackedVector2Array] = []
	for node: MeshInstance3D in bg.find_children("*", "MeshInstance3D", true, false):
		if node.name == "PlazaPaving":
			continue
		if not model.is_ancestor_of(node) and node.name != "yeosu_osm_buildings":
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
		ok = data.get("ok", false) and not data.strips.is_empty() and _clear(data, obstacles) and ok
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
			["gallery", ENTRY, ENTRY + Vector3(0.01, 0.004, -1)],
			["bridge", BRIDGE, BRIDGE + Vector3(0, 0.08, -1)],
			["inside", INSIDE, INSIDE + Vector3(0, 0.15, 1)],
			["pavilion", Vector3(23.43, 1.65, 146.98), Vector3(35, 9, 132)],
			["hall", Vector3(112, 4, 170), Vector3(92, 8, 130)]]:
		camera.position = view[1]
		camera.look_at(model.to_global(view[2]))
		for frame in 5:
			await RenderingServer.frame_post_draw
		if root.get_texture().get_image().save_png(dir.path_join(view[0] + ".png")) != OK:
			return false
	return true
