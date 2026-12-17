shader_type spatial;
varying vec2 plaza;

// 갤러리 기준 미터 좌표를 포장 무늬에 전달한다.
void vertex() {
	plaza = VERTEX.xz;
}

// 남쪽 광장의 휘어지는 띠와 안쪽 직선 띠를 잇고 먼 줄눈은 부드럽게 줄인다.
void fragment() {
	float x = abs(plaza.x) + 0.012 * pow(max(plaza.y - 115.0, 0.0), 2.0);
	vec2 tile = plaza / vec2(0.6, 0.45);
	vec2 edge = abs(fract(tile) - 0.5);
	vec2 aa = max(fwidth(tile), vec2(0.001));
	vec2 seams = smoothstep(vec2(0.488) - aa, vec2(0.5) + aa, edge);
	float grout = max(seams.x, seams.y) * (1.0 - smoothstep(0.06, 0.4, length(aa)));
	vec3 stone = vec3(0.53, 0.52, 0.48);
	if (abs(x - 4.2) < 0.27 || abs(x - 10.8) < 0.38) {
		stone = vec3(0.16, 0.18, 0.19);
	} else if (abs(x - 2.9) < 0.32 || abs(x - 7.6) < 0.5) {
		stone = vec3(0.48, 0.30, 0.21);
	} else if (abs(x - 12.0) < 0.16) {
		stone = vec3(0.76, 0.48, 0.11);
	}
	ALBEDO = stone * (1.0 - grout * 0.29);
	ROUGHNESS = 0.94;
}
