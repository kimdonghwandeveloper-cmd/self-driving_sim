# 여수 컨벤션센터 통로

사용자가 제공한 항공 이미지의 포장 통로를 따라 만든 가상 교육 코스다. 빨간 지적 경계선은 도로 표식으로 쓰지 않았다. 이미지는 GLB의 시각 배경에 내장하지만 원본 PNG는 저장소에 포함하지 않는다.

- `trace.json`: 2048px 폭으로 표시한 이미지의 픽셀 좌표 및 OSM 교량 양 끝 기준점. 두 점으로 축척·회전·이동을 맞춘 근사 정합이다.
- `traced-roads.json`과 각 TOML: 이미지에서 추정한 중심선, 임시 폭 5~6 m. way ID는 프로젝트 내부 식별자다. 실제 차량 통행 여부나 지하·건물 실내 구조는 검증하지 않았다.
- 여섯 통로는 선택 가능한 별도 코스다. 다른 통로와 연결되어 보이는 곳에서도 주행 경계는 선택한 코스 기준이다.
- 재생성은 Rust `convention-map`을 사용한다. [명령과 입력 계약](../../../docs/rust-map-tools.md)을 참고한다. Blender 원본은 UI에서 GLB로 수동 내보내며 Python 스크립트는 사용하지 않는다.
- 항공 이미지는 기존 지형보다 높고 도로보다 낮은 `0.005 m`의 표시 전용 평면이며 충돌체가 없다. 생성기는 기존 OSM 도로·보행로·철도 표시를 사진보다 위로 올리고 절차 도로를 `0.03 m`에 둔다. 절차 코스와 차량은 같은 위경도 원점에서 생성하고 시작점이 대응 도로 메시 위에 있는지 Godot 시험으로 검사한다.
- 원본 캡처의 오른쪽·아래 검은 여백은 `reference_content_size_px`로 제외하고 실제 지도 영역만 UV에 사용한다.
- 좌표 기준과 기존 지도 데이터: © OpenStreetMap contributors · https://www.openstreetmap.org/copyright.

## 통합 브랜치의 배경 분리

현재 HUD·서스펜션·사용자 맵 코스를 유지하기 위해 기존 `background.glb`는 바꾸지 않았다.
컨벤션 코스만 `godot/assets/maps/yeosu-expo/convention-background.glb`를 사용한다.
생성기도 이 별도 파일명으로 내보내며 원래 OSM/사용자 맵 배경을 덮어쓰지 않는다.
이 통로는 기존 이미지로 근사한 고정 교육 코스이며 전국 OSM 블록 선택의 접속 데이터를 추가하는 기능은 아니다.

## 국제관·컨벤션센터 외관

`godot/presentation/yeosu_convention.gd`는 여섯 통로와 여수 `course.toml`에서만 쓰는 표시 전용 근사 모형이다. 원본 GLB를 바꾸지 않고 컨벤션 배경 인스턴스에서 기존 낮은 캐노피를 숨기고 국제관 영역의 단순 건물 면을 제거한다. `custom-roads.toml`은 보행로까지 주행로로 쓰므로 제외한다.

- [여수광양항만공사 시설현황](https://www.ygpa.or.kr/hmpg/ygpa/port/expo/exde/contPageDetail.do?conts_no=7BFF5600438C474BA400D9B410155AF6): 컨벤션센터는 국제관 C동에 있다.
- [엑스포관리 시설 안내](https://www.expo2012.kr/web/bbs/content.php?co_id=sub034_02): 디지털 갤러리 행사 구역 225 × 40 m, 높이 22~24.5 m. [준공 당시 보도](https://www.joongang.co.kr/article/7977313)의 화면 치수 218 × 30.7 m를 별도로 사용한다.
- [전남영상위원회 국제관 외관 자료](https://jnfilm.or.kr/web_jnfilm/jn_ldbview.php?clmsuid=292)는 경사 녹화면·흰색 리브·보행교·기둥 형태의 참고용이다. 사진은 모델에 포함하지 않는다.
- 각 동의 평면과 높이는 배경의 기존 OSM 메시와 항공 이미지에서 단순화한 값이다. 유리창·간판·기둥·차양의 세부 위치와 곡률은 추정이며 실측이나 실제 차량 진입 가능 여부를 보증하지 않는다. 실내 회의장·지하층은 구현하지 않았다.

### 2012년 거리뷰 기준 갤러리

`godot/assets/maps/yeosu-expo/yeosu-gallery.glb`는 기존 지도 원본과 별도로 Blender 5.3.1에서 만든 편집본 `YeosuExpo.blend`의 내보내기 결과다. 미터 단위, glTF +Y Up으로 내보내며 모든 메시의 원점은 갤러리 로컬 원점이다. 각 메시의 변환을 적용한 상태를 유지한다. `yeosu_convention.gd`가 전체를 코스 원점 기준 `(-211.7, 0, 26.55)`에 Y축 `-0.604` rad로 배치한다. 기존 지도 GLB와 달리 `blender-map`을 다시 거치지 않는다.

[네이버 거리뷰 공유 지점](https://naver.me/GXFjgfex)에서 2012-05-03에 촬영된 세 지점을 `world/map.rs`의 `project` 방식으로 투영했다. 아래 값은 촬영 위치이며 구조물의 실측 좌표가 아니다.

| 시점 | 위도, 경도 | 갤러리 로컬 X, Z (m) |
| --- | --- | --- |
| 진입부 | 34.7497265, 127.7462421 | 3.425, 133.374 |
| 보행교 하부 | 34.7499440, 127.7464273 | 3.616, 103.858 |
| 안쪽 | 34.7501615, 127.7466126 | 3.814, 74.337 |

보행교와 양쪽 에스컬레이터, 둥근 외벽·수평 띠창, 원기둥, 아치형 천장과 광장 포장을 근사했다. 에스컬레이터는 정적 모형이다. `DigitalGallery`와 `PlazaPaving`은 Godot에서 각각 절차적 물결과 포장 셰이더를 적용한다. 거리뷰 이미지나 LED 원본 영상은 포함하지 않는다. 기존 연석과 물리 경계는 교육용 경로 그대로다.

`godot/tests/yeosu_landmark_test.gd`는 각 통로의 중심과 좌우 선을 가로막는 지상 구조물이 없는지 확인한다. 화면 실행 시 `-- --capture=<기존 폴더>`를 추가하면 `overview.png`, `gallery.png`, `bridge.png`, `inside.png`, `pavilion.png`, `hall.png`를 저장한다.
