extends PanelContainer
## 경로 코스 목표 도달 때 주행 결과(시간·거리·경로 이탈·충돌)와 다음 행동 버튼을 보여 주는 창.

## 같은 코스를 처음부터 다시 달리기를 요청한다.
signal restart_requested
## 지도에서 다른 경로를 고르기를 요청한다.
signal map_requested
## 메인 메뉴로 돌아가기를 요청한다.
signal menu_requested

var title := Label.new()
var lines := Label.new()
var restart_button := Button.new()
var map_button := Button.new()
var menu_button := Button.new()

## 창의 제목·결과·버튼을 배치하고 처음에는 숨긴다.
func _ready() -> void:
	hide()
	mouse_filter = Control.MOUSE_FILTER_STOP
	var box := StyleBoxFlat.new()
	box.bg_color = Color(0.07, 0.1, 0.14, 0.94)
	box.set_corner_radius_all(12)
	box.set_content_margin_all(22)
	box.border_color = Color("6be6b0")
	box.set_border_width_all(2)
	add_theme_stylebox_override("panel", box)
	var column := VBoxContainer.new()
	column.add_theme_constant_override("separation", 12)
	add_child(column)
	title.text = "도착했습니다"
	title.add_theme_font_size_override("font_size", 30)
	title.add_theme_color_override("font_color", Color("6be6b0"))
	title.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	column.add_child(title)
	lines.add_theme_font_size_override("font_size", 17)
	lines.add_theme_color_override("font_color", Color.WHITE)
	column.add_child(lines)
	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 10)
	row.alignment = BoxContainer.ALIGNMENT_CENTER
	column.add_child(row)
	for entry in [[restart_button, "다시 주행", restart_requested], [map_button, "다른 경로 선택", map_requested], [menu_button, "메뉴로 (Esc)", menu_requested]]:
		var button: Button = entry[0]
		button.text = entry[1]
		button.custom_minimum_size = Vector2(130, 40)
		button.pressed.connect((entry[2] as Signal).emit)
		row.add_child(button)

## 결과 값으로 내용을 채우고 화면 가운데에 띄운다. `result` 키: elapsed_s, distance_m, avg_cte_m, max_cte_m, impacts.
func show_result(result: Dictionary) -> void:
	lines.text = format_result(result)
	show()
	reset_size()
	set_anchors_and_offsets_preset(Control.PRESET_CENTER, Control.PRESET_MODE_MINSIZE)
	restart_button.grab_focus()

## 결과 사전을 사람이 읽는 여러 줄 글로 만든다(시험에서도 쓴다).
static func format_result(result: Dictionary) -> String:
	var seconds := int(round(float(result.get("elapsed_s", 0.0))))
	var impacts := int(result.get("impacts", 0))
	var rows := PackedStringArray([
		"주행 시간  %d분 %02d초" % [seconds / 60, seconds % 60],
		"주행 거리  %.0f m" % float(result.get("distance_m", 0.0)),
		"경로 이탈  평균 %.2f m · 최대 %.2f m" % [float(result.get("avg_cte_m", 0.0)), float(result.get("max_cte_m", 0.0))],
		"연석·장애물 충돌  %d회" % impacts,
	])
	rows.append("충돌 없이 안전하게 도착했습니다." if impacts == 0 else "충돌 기록이 있습니다. 다시 주행해 보세요.")
	return "\n".join(rows)
