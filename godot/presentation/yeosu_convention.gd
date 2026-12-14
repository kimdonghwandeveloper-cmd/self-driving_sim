extends Node3D
## 국제관 전용 표시 모형. 갤러리 장축을 로컬 Z, 바다 쪽을 +X로 둔다.
## 위치는 convention/trace.json과 기존 GLB의 국제관 외곽을 대조한 근삿값이다.

const ORIGIN := Vector3(-211.7, 0, 26.55)
const ANGLE := -0.604
const STEEL := Color("e2e5e4")
const GLASS := Color("395566")
const PANEL := Color("aeb8bc")
const ROOF := Color("5c736d")
const DARK := Color("303e49")
var _batches := {}

## 같은 원점의 여수 코스에만 등록하고 기존 합본 메시의 국제관 부분만 교체한다.
func install(background: Node3D) -> void:
	name = "YeosuConvention"
	background.add_child(self)
	position = ORIGIN
	rotation.y = ANGLE
	var old := background.get_node_or_null("Convention_Gallery_Canopy") as MeshInstance3D
	if old:
		old.hide()
	var buildings := background.get_node_or_null("yeosu_osm_buildings") as MeshInstance3D
	if buildings:
		_remove_old_halls(buildings)
	# 통로에 면한 네 동과 외곽 전시동. 서측 연결로와 중앙 횡단로는 지상에서 비운다.
	_hall(-52, -20, -130, -18, 18)
	_hall(-108, -73, -130, -91, 17)
	_hall(-165, -126, -129, -22, 16)
	_hall(-53, -20, 24, 129, 17)
	_hall(-92, -70, 24, 123, 15)
	_hall(20, 54, -130, -8, 17)
	_hall(75, 105, -126, -14, 17)
	_hall(20, 52, 27, 129, 16)
	_convention_hall()
	_gallery()
	_crosswalk()
	for color: Color in _batches:
		var part := MeshInstance3D.new()
		part.name = "Shell_" + color.to_html(false)
		part.mesh = _batches[color].commit()
		var mat := StandardMaterial3D.new()
		mat.albedo_color = color
		mat.roughness = 0.32 if color == GLASS else 0.78
		part.material_override = mat
		add_child(part)
	_batches.clear()

## 원본 리소스는 유지하고 이 인스턴스에서만 국제관 영역에 완전히 포함된 삼각형을 뺀다.
func _remove_old_halls(buildings: MeshInstance3D) -> void:
	var remaining := ArrayMesh.new()
	var local := global_transform.affine_inverse() * buildings.global_transform
	var district := Rect2(-177, -139, 306, 276)
	for surface in buildings.mesh.get_surface_count():
		var arrays := buildings.mesh.surface_get_arrays(surface)
		var vertices: PackedVector3Array = arrays[Mesh.ARRAY_VERTEX]
		var indices: PackedInt32Array = arrays[Mesh.ARRAY_INDEX] if arrays[Mesh.ARRAY_INDEX] != null else PackedInt32Array(range(vertices.size()))
		var keep := PackedInt32Array()
		for i in range(0, indices.size(), 3):
			for j in 3:
				var v := local * vertices[indices[i + j]]
				if not district.has_point(Vector2(v.x, v.z)):
					keep.append_array(indices.slice(i, i + 3))
					break
		if keep.is_empty():
			continue
		arrays[Mesh.ARRAY_INDEX] = keep
		remaining.add_surface_from_arrays(Mesh.PRIMITIVE_TRIANGLES, arrays)
		remaining.surface_set_material(remaining.get_surface_count() - 1, buildings.mesh.surface_get_material(surface))
	buildings.mesh = remaining

## 공통 외피, 띠창, 지붕 리브와 둥글게 꺾이는 양 끝의 차양을 구성한다.
func _hall(left: float, right: float, front: float, rear: float, height: float) -> void:
	var cx := (left + right) / 2
	var cz := (front + rear) / 2
	var width := right - left
	var length := rear - front
	_box(Vector3(cx, height / 2, cz), Vector3(width, height, length), PANEL)
	for y in [2.2, 7.3, 12.0]:
		_box(Vector3(cx, y, cz), Vector3(width + 0.15, 3.6 if y < 3 else 1.8, length + 0.15), GLASS)
	for y in range(5, int(height), 2):
		_box(Vector3(cx, y, cz), Vector3(width + 0.48, 0.23, length + 0.48), STEEL)
	for x in [left, right]:
		for j in range(1, ceili(length / 5.0)):
			_box(Vector3(x, height / 2, front + j * 5), Vector3(0.42, height, 0.28), STEEL)
	_box(Vector3(cx, height, cz), Vector3(width, 0.25, length), ROOF)
	var ribs := ceili(width / 4.0)
	for i in range(ribs + 1):
		var x := lerpf(left, right, float(i) / ribs)
		_box(Vector3(x, height + 0.3, cz), Vector3(1.15, 0.38, length), STEEL)
		for side in [-1, 1]:
			var z: float = cz + side * length / 2
			var last := Vector3(x, height + 0.3, z)
			for step in range(1, 9):
				var angle := step * PI / 16.0
				var next := Vector3(x, (height + 0.3) * cos(angle), z + side * 8 * sin(angle))
				_beam(last, next, 0.85)
				if i < ribs:
					var span := width / ribs
					var center := (last + next) / 2 + Vector3(span / 2, -0.25, -side * 0.4)
					var inset := Color("63764b") if side > 0 else PANEL
					_box(center, Vector3(span, 0.34, last.distance_to(next) + 0.1), inset, Basis.looking_at(next - last, Vector3.UP))
				last = next

## 중앙 횡단 통로 위에 양쪽 전시동을 잇는 보행교와 교차 가새를 얹는다.
func _crosswalk() -> void:
	for x in [-37, 37]:
		_box(Vector3(x, 8.4, 4), Vector3(9, 0.85, 48), PANEL)
		for side in [-1, 1]:
			var start := Vector3(x + side * 4.4, 8.8, -20)
			_box(start + Vector3(0, 1.6, 24), Vector3(0.24, 0.2, 48), STEEL)
			for j in 12:
				var base := start + Vector3.BACK * j * 4
				_beam(base, base + Vector3(0, 1.6, 4), 0.15)
				_beam(base + Vector3.UP * 1.6, base + Vector3.BACK * 4, 0.15)
			for z in [-10, 18]:
				_box(Vector3(start.x, 4, z), Vector3(0.48, 8, 0.48), STEEL)

## C동 바다 쪽 엑스포홀은 별도 높은 지붕과 유리 로비, 부채꼴 연결 차양으로 구별한다.
func _convention_hall() -> void:
	_box(Vector3(92, 8, 107), Vector3(61, 16, 47), GLASS)
	_box(Vector3(92, 16.6, 107), Vector3(62, 1.4, 48), STEEL)
	_box(Vector3(91, 18.6, 107), Vector3(50, 2.6, 36), PANEL)
	for i in 16:
		_box(Vector3(62 + i * 4, 8, 130.6), Vector3(0.36, 16, 0.45), STEEL)
		_beam(Vector3(62 + i * 4, 17, 83), Vector3(56 + i * 0.5, 18, 23), 1.05)
	for z in range(84, 131, 4):
		_box(Vector3(122.6, 8, z), Vector3(0.44, 16, 0.35), STEEL)
	_box(Vector3(92, 5, 133), Vector3(42, 0.6, 6), STEEL)
	_box(Vector3(92, 9, 130.95), Vector3(40, 4, 0.4), DARK)
	_sign("여수엑스포컨벤션센터", Vector3(92, 9, 131.2), 0, 0.038)
	_sign("C", Vector3(19.7, 10, 44), -PI / 2, 0.105)

## 225 × 40 m 행사 구역에 218 × 30.7 m 천장과 측면 트러스를 두고 교차 통로에는 기둥을 생략한다.
func _gallery() -> void:
	var ceiling := MeshInstance3D.new()
	ceiling.name = "DigitalGallery"
	var screen := BoxMesh.new()
	screen.size = Vector3(30.7, 0.45, 218)
	ceiling.mesh = screen
	ceiling.position.y = 22.25
	var mat := StandardMaterial3D.new()
	mat.albedo_color = DARK
	mat.roughness = 0.95
	ceiling.material_override = mat
	add_child(ceiling)
	for side in [-1, 1]:
		for y in [21.8, 24.2]:
			_box(Vector3(side * 15.6, y, 0), Vector3(0.55, 0.52, 225), STEEL)
		for i in 45:
			var z := -112.5 + i * 5
			var a := Vector3(side * 15.6, 21.8, z)
			var b := Vector3(side * 15.6, 24.2, z + 2.5)
			_beam(a, b, 0.21)
			_beam(b, a + Vector3.BACK * 5, 0.21)
		for i in 16:
			var z := -112.5 + i * 15
			if absf(z - 5) < 13:
				continue
			var base := Vector3(side * 15.6, 0, z)
			_box(base + Vector3.UP * 11, Vector3(0.8, 22, 0.8), STEEL)
			for direction in [-1, 1]:
				_beam(base + Vector3.UP * 14, base + Vector3(0, 21.8, direction * 5), 0.42)
	for i in 46:
		_box(Vector3(0, 23.2, -112.5 + i * 5), Vector3(40, 0.46, 0.4), STEEL)

## 두 점 사이에 기울어진 사각 부재를 배치한다.
func _beam(a: Vector3, b: Vector3, width: float) -> void:
	_box((a + b) / 2, Vector3(width, width * 0.6, a.distance_to(b)), STEEL, Basis.looking_at(b - a, Vector3.UP))

## 같은 외장재의 부재를 한 메시로 합친다.
func _box(center: Vector3, size: Vector3, color: Color, basis := Basis.IDENTITY) -> void:
	if not _batches.has(color):
		_batches[color] = SurfaceTool.new()
		_batches[color].begin(Mesh.PRIMITIVE_TRIANGLES)
	var box := BoxMesh.new()
	box.size = size
	_batches[color].append_from(box, 0, Transform3D(basis, center))

## 주행 방향에서 보이는 시설 식별 문자를 표시한다.
func _sign(text: String, at: Vector3, yaw: float, scale_m: float) -> void:
	var label := Label3D.new()
	label.text = text
	label.font_size = 64
	label.pixel_size = scale_m
	label.position = at
	label.rotation.y = yaw
	label.outline_size = 4
	add_child(label)
