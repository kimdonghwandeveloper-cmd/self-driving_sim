# 여수 엑스포 ~ 소노캄 여수 · 자유 주행

메뉴에서 `여수 엑스포 ~ 소노캄 여수 · 자유 주행`을 선택한다. 코스 ID는
`map:assets/maps/yeosu/park.toml`이다. 국제관 중앙 갤러리 안에서 남측 광장 방향으로 출발한다.
정해진 도착점이나 길 안내가 없는 평면 교육용 코스다.

- 범위: 엑스포대로 동쪽 박람회장, 여니교·주제관·수니교, 아쿠아플라넷,
  베네치아·유탑마리나, 여수신항의 셔틀차로와 소노캄 회차부. 역과 대로 건너편은
  도로·건물을 만들지 않았다. 바깥 육지는 바다와 구분하기 위한 바닥만 있다.
- 자료: [© OpenStreetMap contributors, ODbL](https://www.openstreetmap.org/copyright).
  전국 자료 `korea-data-v2`의 `south-korea-latest.osm.pbf`(SHA-256
  `e7ca48dae35f3f72e23229b0a04317c60db41854980e4898b2dfea4ff4f8037b`)에서
  내부 도로·건물 윤곽을 선별했다. 실제 셔틀차로 표기가 있는 way는 1018717349,
  1046036495, 1046036496이다. 기존 `testdata/yeosu-expo/custom-roads.json`의 해안길과
  `convention/traced-roads.json`의 여섯 통로를 합치고 광장·접속부는 근사했다.
- `roads.json`의 111개 중심선은 `[34.75097, 127.7493575]` 기준 동쪽 +X, 남쪽 +Z(m).
  5~7 m는 교육용 폭이다. 보행로와 부두 연결부도 포함하며 실제 차량 통행 허가·차선·
  일방통행을 나타내지 않는다. Rust가 노면과 연석을 생성한다.
- Blender 배경 `godot/assets/maps/yeosu-expo/park.glb`는 같은 미터 좌표의 지면,
  교량 하부, 빅오와 임시 건물이다. 건물 높이와 해안선은 실측이 아니다.
  배경은 표시 전용이며 별도 건물 충돌체가 없다. 편집본의 도로 곡선과 국제관은
  배경으로 중복 내보내지 않는다. 국제관은 `yeosu_convention.gd`가 별도로 배치한다.
- `godot/tests/yeosu_park_test.gd`는 메뉴 진입, 주요 지점 노면 연결, 건물 하단 침범,
  정차 상태에서 출발을 검사한다. 그래픽 모드에서 `-- --capture=<기존 폴더>`를 붙이면
  `park.png`, `coast.png`, `south.png`를 저장한다.
