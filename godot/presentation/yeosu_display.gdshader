shader_type spatial;
render_mode unshaded;
varying vec2 panel;

// 원본 영상 대신 천장 크기에 맞춘 절차적 해양 무늬를 표시한다.
void vertex() {
	panel = VERTEX.xz;
}

// 여러 파장의 물결과 빛줄기를 합성한다. 재생 시각과 무관한 고정 화면이다.
void fragment() {
	float wave = sin(panel.y * 0.23 + sin(panel.x * 0.36)) + cos(panel.x * 0.3 + panel.y * 0.09);
	float ray = pow(max(0.0, cos(panel.x * 1.25 + wave)), 8.0);
	ALBEDO = mix(vec3(0.006, 0.044, 0.12), vec3(0.015, 0.55, 0.49), wave * 0.24 + 0.5)
		+ vec3(0.12, 0.22, 0.21) * ray;
}
