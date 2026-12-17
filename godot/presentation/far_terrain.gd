extends RefCounted
## 안쪽 경계의 모든 정점을 보존하고 바깥으로 75 m 간격의 사각 고리를 잇는다.

const Terrain = preload("res://presentation/course_terrain.gd")
const STEP := 75.0

## 도로를 다듬은 뒤의 지면과 원경 사이를 같은 정점으로 봉합한다.
static func build(terrain: Terrain, sample: Callable) -> ArrayMesh:
	var surface := SurfaceTool.new()
	surface.begin(Mesh.PRIMITIVE_TRIANGLES)
	var n := terrain._cells
	var corners := [Vector2i.ZERO, Vector2i(n.x, 0), n, Vector2i(0, n.y)]
	for side in 4:
		var start: Vector2i = corners[side]
		var delta: Vector2i = corners[(side + 1) % 4] - start
		var inner := PackedVector3Array()
		for i in range(absi(delta.x + delta.y) + 1):
			var cell := start + delta.sign() * i
			inner.append(terrain._point(cell.x, cell.y))
		for layer in range(1, 41):
			var rect := terrain._bounds.grow(STEP * layer)
			var a := rect.position + rect.size * Vector2(start.sign())
			var b := rect.position + rect.size * Vector2((start + delta).sign())
			var count := ceili(a.distance_to(b) / STEP)
			var outer := PackedVector3Array()
			for i in range(count + 1):
				var p := b if i == count else a.lerp(b, float(i) / count)
				outer.append(Vector3(p.x, sample.call(p.x, p.y), p.y))
			_join(surface, terrain, inner, outer)
			inner = outer
	return surface.commit()

## 양쪽 변에서 다음 정점의 진행률이 작은 쪽부터 연결해 T자 틈을 없앤다.
static func _join(surface: SurfaceTool, terrain: Terrain, inner: PackedVector3Array, outer: PackedVector3Array) -> void:
	var i := 0
	var j := 0
	var n := inner.size() - 1
	var m := outer.size() - 1
	while i < n or j < m:
		if j == m or (i < n and (i + 1) * m <= (j + 1) * n):
			terrain._emit_triangle(surface, inner[i], outer[j], inner[i + 1], Terrain.BASE_COLOR)
			i += 1
		else:
			terrain._emit_triangle(surface, inner[i], outer[j], outer[j + 1], Terrain.BASE_COLOR)
			j += 1
