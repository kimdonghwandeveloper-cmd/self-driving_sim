shader_type spatial;

// UV는 창 칸·층 좌표, UV2는 출입구 열과 1층 상가 여부다. 벽마다 같은 재질을 쓴다.
void fragment() {
	vec2 cell = fract(UV);
	float x = abs(cell.x - 0.5);
	bool shop = UV2.y > 0.5 && UV.y < 1.0;
	bool door = UV.y < 1.0 && floor(UV.x) == round(UV2.x);
	vec3 wall = COLOR.rgb;
	vec3 paint = wall;
	float glass = 0.0;
	if (UV.y < 0.0) {
		paint *= 0.62;
	} else if (cell.y > 0.94) {
		paint *= 0.65;
	} else if (shop && cell.y > 0.73) {
		paint = mix(wall, vec3(0.015, 0.09, 0.13), 0.84);
	} else {
		float width = door ? 0.23 : (shop ? 0.46 : 0.34);
		float sill = door ? 0.0 : (shop ? 0.09 : 0.29);
		float lintel = shop || door ? 0.71 : 0.82;
		if (x < width && cell.y >= sill && cell.y < lintel) {
			paint = wall * 0.23;
			if (x > 0.012 && x < width - 0.025 && cell.y > sill + 0.025 && cell.y < lintel - 0.025) {
				paint = vec3(0.055, 0.105, 0.15) * (door ? 0.55 : 0.7 + cell.y);
				glass = 1.0;
			}
		}
	}
	// 원거리에서 창 격자가 한 픽셀에 겹칠 때 깜빡임을 줄인다.
	float fade = smoothstep(0.15, 0.6, length(fwidth(UV)));
	ALBEDO = mix(paint, wall * 0.76, fade);
	ROUGHNESS = mix(0.86, 0.39, glass * (1.0 - fade));
}
