extends SceneTree

const Models = preload("res://presentation/map_models.gd")
const CourseMesh = preload("res://presentation/course_mesh.gd")
const Drive = preload("res://presentation/drive_screen.gd")

## 장면 트리가 준비된 뒤 표시 모형을 시험한다.
func _initialize() -> void:
	call_deferred("_run")

## 같은 치수에서 용도에 따라 다른 지붕·연석·복장이 생성되는지 확인한다.
func _run() -> void:
	var scene := CourseMesh.new()
	root.add_child(scene)
	var data := {"ok": true, "buildings": [], "strips": [], "colliders": []}
	var ok := true
	for i in 3:
		var x := (i - 1) * 10.0
		var style: String = ["residential", "commercial", "industrial"][i]
		var surface: String = ["pavers", "asphalt", "concrete"][i]
		var points := PackedVector3Array([Vector3(x + 4, 0, -1), Vector3(x - 4, 0, -1),
			Vector3(x - 4, 0, -7), Vector3(x + 4, 0, -7)])
		data.buildings.append({"id": str(i), "facade": style, "footprint": points, "height_m": 6.0})
		var rise := Models.roof_rise(points, style, 6.0)
		ok = ok and (rise == 0.0) == (i == 1)
		data.strips.append({"kind": "road", "surface": surface,
			"left": PackedVector3Array([Vector3(x - 5, 0, 3), Vector3(x + 5, 0, 3)]),
			"right": PackedVector3Array([Vector3(x - 5, 0, 9), Vector3(x + 5, 0, 9)])})
		var count := 10 if i == 1 else 1
		var length := 10.0 / count
		var h := 0.12 if i == 0 else 0.25
		ok = ok and Models.curb_profile(0.3, h, length).size() == [4, 8, 6][i]
		for j in count:
			data.colliders.append({"kind": "curb", "height_m": h, "rect": {
				"size": Vector2(0.3, length), "heading_rad": PI / 2,
				"center": Vector3(x - 5 + (j + 0.5) * length, 0, 2.85)}})
	scene.build(data)
	var roofs := scene.get_node("Buildings_Roofs") as MeshInstance3D
	ok = ok and roofs.mesh.get_surface_count() == 1 and is_equal_approx(roofs.get_aabb().end.y, 6.0)
	ok = ok and scene.get_node("Colliders_curb").mesh.get_surface_count() == 1
	var person := {"id": "walk-0", "position": Vector3.ZERO}
	for style in ["school", "industrial", "commercial"]:
		var buildings := [{"facade": style, "footprint": data.buildings[1].footprint}]
		var outfit := Drive._pedestrian_style(person, buildings)
		ok = ok and outfit == Drive._pedestrian_style(person, buildings)
		ok = ok and outfit in {"school": ["backpack", "casual"], "industrial": ["work", "cap"], "commercial": ["coat", "casual"]}[style]
	var parts := ["Torso", "Head/Brim", "Torso/Backpack", "Torso/Coat", "Torso/Vest"]
	for i in 5:
		var model := Drive._make_hazard(Vector3(0.6, 1.7, 0.6), ["casual", "cap", "backpack", "coat", "work"][i])
		scene.add_child(model)
		model.position = Vector3((i - 2) * 3.5, 0.012, 4.5)
		model.rotation.y = 0.5 if i == 2 else PI - 0.5
		ok = ok and model.has_node(parts[i]) and model.has_node("LeftArm")
	for arg in OS.get_cmdline_user_args():
		if arg.begins_with("--capture="):
			ok = await _capture(scene, arg.trim_prefix("--capture=")) and ok
	print("MAP MODELS ", ok)
	scene.free()
	quit(0 if ok else 1)

## 선택 인자가 있으면 시험용 거리의 모형을 한 장으로 저장한다.
func _capture(scene: Node3D, path: String) -> bool:
	var camera := Camera3D.new()
	scene.add_child(camera)
	camera.position = Vector3(0, 10, 23)
	camera.fov = 43
	camera.look_at(Vector3(0, 2.4, 1))
	camera.current = true
	var light := DirectionalLight3D.new()
	scene.add_child(light)
	light.rotation_degrees = Vector3(-52, -25, 0)
	light.shadow_enabled = true
	var floor_node := MeshInstance3D.new()
	floor_node.mesh = PlaneMesh.new()
	(floor_node.mesh as PlaneMesh).size = Vector2(100, 100)
	floor_node.material_override = CourseMesh.material(Color("849673"))
	scene.add_child(floor_node)
	for i in 6:
		await RenderingServer.frame_post_draw
	return root.get_texture().get_image().save_png(path) == OK
