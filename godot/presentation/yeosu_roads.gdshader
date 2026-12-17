shader_type spatial;
render_mode cull_disabled;
varying vec2 ground;

// 도로 면이 겹치는 교차로도 같은 위치에서는 같은 재질로 그린다.
void vertex() {
	ground = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xz;
}

// 타일 줄눈이 멀리서 깜빡이지 않도록 화면상의 변화량으로 폭을 보정한다.
float paving(vec2 p) {
	vec2 aa = max(fwidth(p), vec2(0.001));
	vec2 joint = smoothstep(vec2(0.475) - aa, vec2(0.5) + aa, abs(fract(p) - 0.5));
	return 1.0 - 0.32 * max(joint.x, joint.y) * (1.0 - smoothstep(0.12, 0.5, length(aa)));
}

// 북쪽 전시장·해안·공원 산책로는 판석, 신항 주차열은 블록, 진입 차도는 아스팔트다.
void fragment() {
	vec2 axis = vec2(0.77, 0.638);
	vec2 local = vec2(dot(ground, axis), dot(ground, vec2(-axis.y, axis.x)));
	float slab = paving(local / vec2(0.62, 0.4));
	float block = paving(local / vec2(0.31, 0.16));
	float variation = fract(sin(dot(floor(local / vec2(0.62, 0.4)), vec2(49.1, 17.7))) * 113.74);
	vec3 color = vec3(0.118, 0.132, 0.137);
	bool waterfront = ground.y < 560.0 && ground.x > -295.0 && ground.x > ground.y * 0.76 - 405.0;
	bool garden = ground.y > 932.0 && ground.y < 1052.0 && ground.x > 311.0 && ground.x < 371.0;
	bool aquarium = ground.y >= 560.0 && ground.y < 620.0 && ground.x > 36.0 && ground.x < 100.0;
	if (waterfront || garden || aquarium) {
		color = vec3(0.45, 0.445, 0.41) * (0.82 + variation * 0.21) * slab;
	} else if (ground.y > 750.0 && ground.x < 365.0 && local.y > 454.0 && local.y < 540.0) {
		color = vec3(0.23, 0.24, 0.24) * block;
	}
	ALBEDO = color;
	ROUGHNESS = 0.92;
}
