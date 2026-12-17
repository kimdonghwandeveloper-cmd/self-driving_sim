extends Node3D
## 교육용 승하차 지점. 좌표는 후륜축 정차 위치, 방향은 코스의 진행 벡터다.

const STOPS := [
	["국제관", Vector2(-280, 158.5), Vector2(39, 29)],
	["아쿠아플라넷", Vector2(-119, 520.8), Vector2(119.2, 123.9)],
	["여수신항", Vector2(324, 833.3), Vector2(90, 12.4)],
	["소노캄 여수", Vector2(508.4, 966.3), Vector2(1, 0)],
]
const DWELL_TICKS := 128
const RADIUS_M := 5.0
var served := 0
var _next := 1
var _ticks := 0
var _last_tick := -1

## 승하차 위치에는 노란 테두리, 차도 밖에는 정류장 표지판과 볼라드를 설치한다.
func build() -> void:
	name = "YeosuStops"
	for i in STOPS.size():
		var stop: Array = STOPS[i]
		var point: Vector2 = stop[1]
		var direction: Vector2 = stop[2]
		var root := Node3D.new()
		root.name = "Stop%d" % i
		add_child(root)
		root.position = Vector3(point.x, 0, point.y)
		root.rotation.y = atan2(-direction.x, -direction.y)
		var gold := Color("ffbf35")
		# 왕복 구간은 중앙선을 비우고 진행 방향 오른쪽에 정차한다. 회차장은 단일 차로다.
		var lateral := 1.5 if i < STOPS.size() - 1 else 0.0
		for side in [-1, 1]:
			_box(root, "Side", Vector3(lateral + side * 1.28, 0.056, -1.4), Vector3(0.11, 0.008, 7), gold)
			_box(root, "End", Vector3(lateral, 0.056, -1.4 + side * 3.5), Vector3(2.67, 0.008, 0.11), gold)
			_box(root, "Bollard", Vector3(4.15, 0.43, side * 1.8), Vector3(0.21, 0.86, 0.21), gold)
		_box(root, "Post", Vector3(4.4, 1.55, 0), Vector3(0.16, 3.1, 0.16), Color("344552"))
		_box(root, "Board", Vector3(4.4, 2.75, 0), Vector3(2.15, 1.18, 0.13), Color("16655f"))
		var label := Label3D.new()
		label.position = Vector3(4.4, 2.75, 0.08)
		label.font_size = 48
		label.pixel_size = 0.006
		label.text = "셔틀 %02d\n%s" % [i + 1, stop[0]]
		root.add_child(label)

## 표시 부재를 정류장 로컬 좌표에 놓는다.
func _box(parent: Node3D, part: String, center: Vector3, size: Vector3, color: Color) -> void:
	var node := MeshInstance3D.new()
	node.name = part
	var box := BoxMesh.new()
	box.size = size
	node.mesh = box
	node.position = center
	node.material_override = preload("res://presentation/course_mesh.gd").material(color)
	parent.add_child(node)

## 출발점 복귀 시 처리한 정류장과 누적 시간을 지운다.
func reset() -> void:
	served = 0
	_next = 1
	_ticks = 0
	_last_tick = -1

## 중간 정류장 반경 내에서 연속 2초 정차해야 승하차로 인정한다.
func advance(pos: Vector3, speed: float, tick: int) -> void:
	if tick == _last_tick or _next >= STOPS.size() - 1:
		return
	_last_tick = tick
	var local_pos: Vector3 = get_child(_next).to_local(pos)
	if _in_bay(local_pos) and absf(speed) < 0.1:
		_ticks += 1
		if _ticks >= DWELL_TICKS:
			served += 1
			_next += 1
			_ticks = 0
	else:
		_ticks = 0
		if local_pos.z < -12.0:
			_next += 1

## 후륜축이 중간 정류장의 진행 차로와 노란 테두리 안에 있는지 확인한다.
func _in_bay(p: Vector3) -> bool:
	return absf(p.x - 1.5) <= 1.28 and absf(p.z + 1.4) <= 3.5

## 정차 남은 시간과 다음 정류장까지의 직선거리를 안내한다.
func hint(pos: Vector3, offset_m: float) -> String:
	if offset_m > 15:
		return "경로 이탈 · 안내선으로 복귀하세요"
	var stop: Array = STOPS[_next]
	var distance := Vector2(pos.x, pos.z).distance_to(stop[1])
	if _next < STOPS.size() - 1:
		if _in_bay(get_child(_next).to_local(pos)):
			return "%s · 정차 %.1f초 남음" % [stop[0], (DWELL_TICKS - _ticks) / 64.0]
		if distance <= RADIUS_M:
			return "%s · 오른쪽 노란 칸에 정차하세요" % stop[0]
	return "다음: %s · 직선 %d m" % [stop[0], ceili(distance)]
