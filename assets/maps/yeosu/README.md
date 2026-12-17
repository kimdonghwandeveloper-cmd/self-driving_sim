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
  조감도 `park.png`, `coast.png`, `south.png`와 비교용 시점 7장을 저장한다.

## 거리뷰 비교 기준

표의 좌표는 네이버 거리뷰의 촬영 위치를 코스 원점 기준 미터로 반올림한 값이다.
날짜가 다른 장면을 조합한 교육용 근사 지도이며 사진·파노라마 자체는 배포하지 않는다.
`yeosu_park_test.gd`의 비교 카메라는 이 좌표에서 높이 1.65 m로 건물을 바라본다.
화각과 높이, 건축 치수, 도색·가로수 간격은 실측값이 아니다.

| 시점 | X, Z | 촬영일 | 네이버 파노라마 ID | 반영 요소 |
| --- | --- | --- | --- | --- |
| bridge | -41, 147 | 2012-05-03 | `7O4cp-rrmDr1hokpIQgnEw` | 여니교 판석·가장자리·난간 |
| theme | 54, 247 | 2012-05-03 | `MNVKBY2k_Y_DiEpXv2lyTA` | 주제관 수직 외피와 그늘막 |
| memorial | -181, 241 | 2012-05-03 | `MCTdeedlTAA9E0s0l5jpNw` | 기념관 상단 철골 |
| aqua | -125, 426 | 2012-05-03 | `XYVZnrmW8hX_RtWUt49vYA` | 아쿠아플라넷 어두운 외장과 붉은 띠 |
| hotels | 97, 673 | 2025-05-13 | `szA4oBYnS-5OJ1LG8ZqIlw` | 호텔 쪽 천막과 횡단부 |
| port | 385, 911 | 2025-05-13 | `Gztuf55D8Qjm8hritXZLIQ` | 여수신항 도로 경계와 식재 |
| sono | 381, 905 | 2025-05-13 | `Th7zAW7BsFZeRKMwEIo3Fg` | 소노캄 저층 곡면·상단부 |

소노캄 회차부(`Aziytpscmr9AIlclJ3_WvQ`, 2026-02-06), 유탑마리나
(`Z7jEByTPPF9-N_9SOrRqOQ`, 2025-05-13), 베네치아(`3vlM8ZNWz-hfqQmF3AuUSw`,
2023-12-24)도 외관 참고용으로 사용했다. 2012년 사진에 없는 신축 시설은 OSM 윤곽과
임시 높이를 유지한다. 노면·연석의 물리 형상은 `roads.json`이 계속 담당하며,
`park.glb`의 표식과 시설물은 시각 참고용이다.
