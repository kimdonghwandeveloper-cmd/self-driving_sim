extends SceneTree
const Terrain = preload("res://presentation/course_terrain.gd")
const Far = preload("res://presentation/far_terrain.gd")

## 외곽으로 갈수록 높아지는 시험용 경사를 만든다.
func _slope(x: float, z: float) -> float:
	return Vector2(x, z).length() * 0.05

## 안쪽 경계의 수정된 높이와 바깥 범위 및 삼각형 방향을 확인한다.
func _initialize() -> void:
	var terrain := Terrain.new(Rect2(0, 0, 113, 51), _slope)
	terrain.clear_road(Vector3.ZERO, Vector3.RIGHT, Vector3.BACK)
	var mesh := Far.build(terrain, _slope)
	var arrays := mesh.surface_get_arrays(0)
	var vertices: PackedVector3Array = arrays[Mesh.ARRAY_VERTEX]
	var ok := mesh.get_aabb().size.x >= 6113.0
	for x in range(terrain._cells.x + 1):
		ok = ok and vertices.has(terrain._point(x, 0))
	for normal: Vector3 in arrays[Mesh.ARRAY_NORMAL]:
		ok = ok and normal.y > 0.0
	print("FAR TERRAIN ", ok)
	quit(0 if ok else 1)
