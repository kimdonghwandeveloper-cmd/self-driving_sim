extends RefCounted
## 지도 치수에 맞추는 표시 전용 모형. 물리 경계와 경로 자체는 바꾸지 않는다.

## 6 m 반복 구간에 콘크리트 판 또는 엇갈린 보도블록 줄눈을 넣는다.
static func pavement_texture(pavers: bool, dark: Color, light: Color) -> ImageTexture:
	var image := Image.create(384, 384, false, Image.FORMAT_RGB8)
	image.fill(dark.darkened(0.32))
	var cell := Vector2i(24, 12) if pavers else Vector2i(192, 192)
	var rng := RandomNumberGenerator.new()
	rng.seed = 174
	for y in range(0, 384, cell.y):
		var shift := 12 if pavers and y % 24 != 0 else 0
		for x in range(0, 384, cell.x):
			var color := dark.lerp(light, rng.randf_range(0.25, 0.85))
			var rect := Rect2i(Vector2i(x + shift, y), cell - Vector2i.ONE)
			image.fill_rect(rect, color)
			if rect.end.x > 384:
				rect.position.x -= 384
				image.fill_rect(rect, color)
	image.generate_mipmaps()
	return ImageTexture.create_from_image(image)

## 낮은 연석은 완경사, 짧은 연결부는 둥근 모서리, 긴 구간은 사선 모서리로 만든다.
static func curb_profile(width: float, height: float, length: float) -> PackedVector2Array:
	var x := width * 0.5
	var cut := minf(x * 0.35, height * 0.3)
	var side := PackedVector2Array([Vector2(-x, 0)])
	if height <= 0.15:
		side.append(Vector2(-x * 0.42, height))
	else:
		side.append(Vector2(-x, height - cut))
		if length < 2.0:
			side.append(Vector2(-x + cut * 0.293, height - cut * 0.293))
		side.append(Vector2(-x + cut, height))
	for i in range(side.size() - 1, -1, -1):
		side.append(Vector2(-side[i].x, side[i].y))
	return side

## 도로의 기존 충돌 직사각형 안에서 단면을 길이 방향으로 연결해 경사면을 따라간다.
static func append_curb(tool: SurfaceTool, rect: Dictionary, height: float, sample: Callable, step: float) -> void:
	var width: float = rect.size.x
	var length: float = rect.size.y
	var angle: float = rect.heading_rad
	if width > length:
		width = rect.size.y
		length = rect.size.x
		angle += PI * 0.5
	var basis := Basis(Vector3.UP, angle)
	var profile := curb_profile(width, height, length)
	var steps := maxi(1, ceili(length / step)) if sample.is_valid() else 1
	var previous := PackedVector3Array()
	for j in range(steps + 1):
		var row := PackedVector3Array()
		var z := length * (float(j) / steps - 0.5)
		for p in profile:
			var v: Vector3 = rect.center + basis * Vector3(p.x, p.y, z)
			if sample.is_valid():
				v.y += float(sample.call(v.x, v.z))
			row.append(v)
		if j == 0 or j == steps:
			for i in range(1, row.size() - 1):
				if j == 0:
					_triangle(tool, row[0], row[i + 1], row[i])
				else:
					_triangle(tool, row[0], row[i], row[i + 1])
		if j > 0:
			for i in row.size():
				var next := (i + 1) % row.size()
				_triangle(tool, previous[i], previous[next], row[i])
				_triangle(tool, previous[next], row[next], row[i])
		previous = row

## 삼각형마다 바깥 법선을 구해 같은 연석 배치에 추가한다.
static func _triangle(tool: SurfaceTool, a: Vector3, b: Vector3, c: Vector3) -> void:
	tool.set_normal((c - a).cross(b - a).normalized())
	tool.add_vertex(a)
	tool.add_vertex(b)
	tool.add_vertex(c)

## 볼록한 사각 저층 주택·공장만 경사 지붕을 적용하고 복잡한 윤곽은 평지붕을 유지한다.
static func roof_rise(points: PackedVector3Array, style: String, height: float) -> float:
	if points.size() != 4 or height > 12.0 or style not in ["residential", "industrial"]:
		return 0.0
	var span := INF
	for i in 4:
		var edge := points[(i + 1) % 4] - points[i]
		var next := points[(i + 2) % 4] - points[(i + 1) % 4]
		if edge.cross(next).y >= -0.01:
			return 0.0
		span = minf(span, edge.length())
	if span < 3.0:
		return 0.0
	return minf(height * 0.2, span * (0.1 if style == "industrial" else 0.23))

## 긴 변을 따라 용마루를 두고 주택은 네 면을 경사지게, 공장은 양 끝을 수직으로 막는다.
static func pitched_roof(points: PackedVector3Array, eaves: float, rise: float, industrial: bool) -> PackedVector3Array:
	var offset := 0 if points[0].distance_to(points[1]) >= points[1].distance_to(points[2]) else 1
	var p := PackedVector3Array()
	for i in 4:
		var v := points[(i + offset) % 4]
		p.append(Vector3(v.x, eaves, v.z))
	var a := (p[0] + p[3]) * 0.5 + Vector3.UP * rise
	var b := (p[1] + p[2]) * 0.5 + Vector3.UP * rise
	var inset := 0.0 if industrial else 0.22
	var l := a.lerp(b, inset)
	var r := b.lerp(a, inset)
	return PackedVector3Array([p[0], p[1], r, p[0], r, l, p[1], p[2], r,
		p[2], p[3], l, p[2], l, r, p[3], p[0], l])
