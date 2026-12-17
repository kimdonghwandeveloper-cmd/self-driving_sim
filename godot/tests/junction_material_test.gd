extends SceneTree
## 여수 스냅샷 사본에 합성 재질을 입혀 Rust 변환과 Godot의 교차로 배칭을 함께 확인한다.
const CourseMesh = preload("res://presentation/course_mesh.gd")

## 시험 노드를 루트에 안전하게 추가할 수 있는 프레임에 실행한다.
func _initialize() -> void:
	call_deferred("_run")

## 원본 좌표와 경로를 유지한 채 모든 팔을 모래로 바꿔 접속면과 띠의 재질이 일치하는지 본다.
func _run() -> void:
	var src := "res://../testdata/yeosu-expo/"
	var graph_name := "graph-2026-11-06.osm.json"
	var dir := "user://surface-test-%d" % OS.get_process_id()
	DirAccess.make_dir_recursive_absolute(ProjectSettings.globalize_path(dir))
	var graph: Dictionary = JSON.parse_string(FileAccess.get_file_as_string(src + graph_name))
	for element in graph.elements:
		element.id = int(element.id)
		if element.type == "way":
			element.tags.surface = "sand"
			for i in element.nodes.size():
				element.nodes[i] = int(element.nodes[i])
	var graph_path := dir.path_join(graph_name)
	var route_path := dir.path_join("route.toml")
	_write(graph_path, JSON.stringify(graph))
	_write(route_path, FileAccess.get_file_as_string(src + "route-junctions.toml"))
	var data: Dictionary = ClassDB.class_call_static("SimCourse", "build", "map:" + ProjectSettings.globalize_path(route_path))
	var ok: bool = data.get("ok", false) and not data.get("areas", []).is_empty()
	var mesh := CourseMesh.new()
	root.add_child(mesh)
	if ok:
		for area in data.areas:
			ok = ok and area.get("surface") == "sand"
		mesh.build(data)
		ok = ok and mesh.get_node_or_null("Colliders_wall") == null
		var material_count := 0
		var sand: Material
		for node in mesh.get_children():
			if node.has_meta("road_surface"):
				if sand == null:
					sand = node.material_override
				ok = ok and sand != null and node.material_override == sand
				material_count += 1
		ok = ok and material_count >= 2
		for arg in OS.get_cmdline_user_args():
			if arg.begins_with("--capture="):
				ok = await _capture(mesh, data.areas[0].center, arg.trim_prefix("--capture=")) and ok
	mesh.free()
	for path in [route_path, graph_path, dir]:
		DirAccess.remove_absolute(ProjectSettings.globalize_path(path))
	if ok: print("JUNCTION MATERIAL OK")
	else: printerr("JUNCTION MATERIAL FAIL ", data.get("error", "material mismatch"))
	quit(0 if ok else 1)

## 첫 교차로 주변을 위에서 렌더링한다. 캡처는 표시 장치가 있는 실행에서만 요청한다.
func _capture(mesh: Node3D, center: Vector3, path: String) -> bool:
	root.size = Vector2i(800, 600)
	var camera := Camera3D.new()
	mesh.add_child(camera)
	camera.position = center + Vector3(0, 26, 12)
	camera.look_at(center)
	camera.current = true
	var light := DirectionalLight3D.new()
	mesh.add_child(light)
	light.rotation_degrees = Vector3(-65, 25, 0)
	await RenderingServer.frame_post_draw
	return root.get_texture().get_image().save_png(path) == OK

## 임시 경로 파일과 스냅샷을 기록한 뒤 파일을 닫는다.
func _write(path: String, content: String) -> void:
	var file := FileAccess.open(path, FileAccess.WRITE)
	file.store_string(content)
	file.close()
