extends SceneTree
const CourseMesh = preload("res://presentation/course_mesh.gd")

## 수백 채가 한 표면을 공유하고 같은 건물의 창·출입구·색이 재현되는지 확인한다.
func _initialize() -> void:
	var buildings := []
	for i in 300:
		var a := Vector3(i * 20, 0, 0)
		buildings.append({
			"id": "way/%d" % i, "facade": "school" if i % 2 else "commercial",
			"height_m": 12, "levels": 3,
			"footprint": PackedVector3Array([a, a + Vector3(15,0,0), a + Vector3(15,0,8), a + Vector3(0,0,8)])
		})
	var node := CourseMesh.new()
	root.add_child(node)
	var previous := []
	var ok := true
	for pass_index in 2:
		node.build({"ok": true, "buildings": buildings})
		var walls := node.get_node("Buildings_Walls") as MeshInstance3D
		var arrays := walls.mesh.surface_get_arrays(0)
		ok = ok and walls.mesh.get_surface_count() == 1 and walls.material_override is ShaderMaterial
		ok = ok and arrays[Mesh.ARRAY_VERTEX].size() == 7200 and arrays[Mesh.ARRAY_TEX_UV][2].y == 3
		ok = ok and arrays[Mesh.ARRAY_TEX_UV2][0].x >= 0 and arrays[Mesh.ARRAY_TEX_UV2][0].y == 1
		ok = ok and arrays[Mesh.ARRAY_COLOR][0] != arrays[Mesh.ARRAY_COLOR][24]
		if pass_index == 1:
			ok = ok and arrays == previous
		previous = arrays
	node.free()
	print("BUILDING FACADE ", ok)
	quit(0 if ok else 1)
