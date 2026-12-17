extends Node3D
## Rust가 노면을 구성할 때 읽은 동일한 중심선 자료로 보행로와 셔틀차로를 구분한다.

const PATH := "res://../assets/maps/yeosu/roads.json"
const WALK := "pedestrian"
const SHUTTLE := "shuttle"
const CELL_M := 20.0
var _cells := {}

## 보행 포장은 차도보다 낮게 깔고 셔틀 안내 띠는 차선 표시 아래에 그린다.
func build() -> void:
	var data: Dictionary = JSON.parse_string(FileAccess.get_file_as_string(PATH))
	var batches := {WALK: SurfaceTool.new(), SHUTTLE: SurfaceTool.new()}
	for tool: SurfaceTool in batches.values():
		tool.begin(Mesh.PRIMITIVE_TRIANGLES)
		tool.set_normal(Vector3.UP)
	for line: Dictionary in data.lines:
		var usage := str(line.get("usage", "road"))
		if not batches.has(usage):
			continue
		var points := PackedVector2Array()
		for p in line.points:
			points.append(Vector2(p[0], p[1]))
		if line.closed:
			points.append(points[0])
		var radius := float(line.width_m) * 0.5
		for i in range(1, points.size()):
			_index(points[i - 1], points[i], radius, usage)
		var width := radius if usage == WALK else 0.65
		var y := 0.008 if usage == WALK else 0.018
		for polygon in Geometry2D.offset_polyline(points, width, Geometry2D.JOIN_ROUND, Geometry2D.END_ROUND):
			for index in Geometry2D.triangulate_polygon(polygon):
				var p: Vector2 = polygon[index]
				batches[usage].add_vertex(Vector3(p.x, y, p.y))
	for usage in batches:
		var node := MeshInstance3D.new()
		node.name = usage
		node.mesh = batches[usage].commit()
		var mat := StandardMaterial3D.new()
		if usage == WALK:
			mat = preload("res://presentation/course_mesh.gd").textured("pavers", Color("af9474"), Color("ead5b3"), 9.0)
		else:
			mat.albedo_color = Color("178d91")
		mat.cull_mode = BaseMaterial3D.CULL_DISABLED
		mat.roughness = 0.95
		node.material_override = mat
		add_child(node)

## 차량 주변만 검사할 수 있게 선분을 너비를 포함한 격자에 등록한다.
func _index(a: Vector2, b: Vector2, radius: float, usage: String) -> void:
	var lo := ((a.min(b) - Vector2.ONE * radius) / CELL_M).floor()
	var hi := ((a.max(b) + Vector2.ONE * radius) / CELL_M).floor()
	for x in range(int(lo.x), int(hi.x) + 1):
		for z in range(int(lo.y), int(hi.y) + 1):
			var cell := Vector2i(x, z)
			if not _cells.has(cell):
				_cells[cell] = []
			_cells[cell].append([a, b, radius, usage])

## 실제 노면이 있는 교차부는 보행로가 겹쳐도 차도 판정을 우선한다.
func usage_at(position_3d: Vector3, on_road: bool) -> String:
	var point := Vector2(position_3d.x, position_3d.z)
	var cell := Vector2i((point / CELL_M).floor())
	var expected := SHUTTLE if on_road else WALK
	for segment in _cells.get(cell, []):
		if segment[3] != expected:
			continue
		var nearest := Geometry2D.get_closest_point_to_segment(point, segment[0], segment[1])
		if point.distance_to(nearest) <= segment[2]:
			return segment[3]
	return "road" if on_road else "outside"
