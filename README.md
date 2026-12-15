# i-got-new-drum (`ignd`)

스네어 드럼의 구조와 물성, 타격을 숫자로 적으면 물리 모델이 소리를 계산하는 오프라인 렌더러입니다. 샘플을 쓰지 않습니다. Rust로 썼고, 취미이자 연구 프로젝트입니다.

**연구 보고서:** 지금까지의 모델, 실험 방법, 결과, 한계를 논문 형식으로 정리한 글이 [`docs/paper.md`](docs/paper.md)에 있습니다. 처음 읽는다면 거기서 시작하세요.

## 지금 상태 (2026-12-15)

**소리는 아직 스네어라고 할 수 없습니다.** 물리 구현은 동작하고 시험을 통과하지만, 소리는 미해결 연구 항목입니다. 연구용 프리셋은 한 사람의 귀에 "스네어 같다"는 평을 받았으나 수치 게이트(G2)는 통과하지 못했습니다.

| 구성 | 청취 의견 (한 사람, 원문) | 어디서 쓰나 |
|---|---|---|
| 기본값 (`ignd render`) | "그냥 고무줄로 드럼 막 치는 느낌인디;" | CLI |
| 촘촘한 공기의 믹스 (P1·Q1) | "오? 5번이 최고다", "이게 완전 좋진않은데 스네어 많이 비슷해졌네" | 실험 예제 (한 타에 약 2분) |
| 연구용 구성 (`Sci`, 성긴 공기) | "그나마 고르자면 … 뮤트가 안된느낌이네" | 실험 예제 (한 타에 약 12초) |
| 연구용 프리셋 (`research_close_mic` = `Sc`) | 촘촘한 공기와 구별됨(3/3), 녹음에 가까운 쪽은 모름. "텅 빈 소리 같은 느낌" | `ignd render` (한 타 약 15–20초, 실측 16.6초, 2.5초 연타 약 72초) |
| 스튜디오 (2026-12-15부터 연구용 프리셋 전용) | "아 이소린가? 이게 맞는듯 근데 뭔가 울림이 적다 잔향이 짦다해야하나", "소리 잘 나네". 가장자리 키는 "좀 낫네", 안쪽 키의 자리를 한가운데에서 30%로 옮긴 뒤 "낫네". "로딩이 너무 오래걸리는데" | `ignd serve` (기본 명세는 `examples/snare_research_close_mic.json`, 키 연주용 여섯 타 약 13초, 패드 한 타 약 10초) |

연구용 구성은 촘촘한 공기와 성긴 공기의 선호가 갈리지 않아(세 판에서 하나씩) 빠른 쪽을 고른 것이며, 소리가 더 좋다는 뜻이 아닙니다. 기본값에 채택하지 않았습니다. 게이트 통과는 기획서의 수치 기준으로만 판정하고, 귀의 의견만으로 통과시키지 않기 때문입니다.

| 게이트 | 내용 | 상태 |
|---|---|---|
| G0 | 단일 막, `render`·`diagnose` | 구현됨(기준 출력과 시험 있음) |
| G0.5 | 솔버 비교 | 2D FDTD를 메인 솔버로 채택. 단일 스레드 프리뷰 예산(2 s)은 불합격이고 기획서 12절의 fallback으로 정함 |
| G1 | 두 막 + 공기 + 와이어 20줄 + 레버 | 구현됨. 클릭 Guard는 첫 설계가 실패해 다시 등록한 기준으로 통과. 와이어의 마찰은 없음. 소리는 연구 중 |
| G1.5 | 로컬 패드(`ignd serve`) | 초경량 판 구현됨(클릭 패드, 키 연주, 프리뷰 캐시, 진단 표시). 게이트 판정은 아직 |
| G2 | 보정, A/B 비교기 | 계측 합격선 동결(2026-12-14), 데이터 3분할(봉인 holdout 15). 0라운드: 기본 경로·프리셋 모두 불합격. 1라운드(윗막 장력 변조): 불합격, 롤백. 2라운드(와이어 자중 처짐): 불합격, 롤백 |
| G3 | AI 튜닝 루프, 8러그 장력 | 8러그 비균일 장력장(`lug_tensions_n_per_m`), `ignd hill-climb`(Guard 1·2·5 자동 기각), `AGENTS.md`, 스튜디오 8러그·히트맵·키맵 UI. 게이트 판정은 아직 |
| G4 | 공간·마이크 | 직육면체 방 ISM RIR(프리셋 4종, 독립 오라클과 일치), 가상 마이크(omni·cardioid·figure8, 막별 점 음원, `out.<id>.wav`·`out.mix.wav`), 스튜디오 평면도. 등록 시험 2건 불합격(anechoic 감쇠 정의 불가, 실제 렌더 극성 기준), log에 기록. 실제 다중 마이크 녹음(CrocellKit)이 없어 녹음과의 비교는 아직. 연구용 프리셋에 방을 붙이는 실험은 귀에서 낙제해 롤백(2026-12-15) |
| G5 이후 | 풀 킷 | 시작 전 |

전체 계획은 `i_got_new_drum_prd_v2_8.md`에 있습니다.

## 빠른 시작

Rust stable이 필요합니다.

```sh
cargo build --release
./target/release/ignd render examples/snare_14x5_5_roll.json -o target/roll.wav
./target/release/ignd diagnose target/roll.wav
```

- 출력은 48 kHz 24-bit WAV와 같은 이름의 `.manifest.json`(설정, 근사 목록, 구현하지 않은 것, 진단 값)입니다.
- 위 예제(2.5초, 타격 5번과 레버 전환)는 개발 머신(Apple Silicon)에서 39초 걸립니다.
- `--unhinged`는 물성·치수 제한을 풉니다(수치 방어선은 그대로). 예: `examples/snare_unhinged.json`(지름 2 m, 와이어 100줄).

### 진단과 비교 (`diagnose`, `compare`)

```sh
./target/release/ignd diagnose target/roll.wav
./target/release/ignd compare target/roll.wav reference-data/drskit/2-Snare.wav --reference-channel 9
```

- 읽는 WAV: 16/24/32비트 정수 PCM, 32비트 float PCM. 채널이 여럿이면 `--channel <n>`(0부터)으로 고릅니다. `compare`에서 참조 쪽만 다르면 `--reference-channel <n>`을 씁니다.
- `diagnose`는 JSON으로 다음을 냅니다.
  - 기존 지표: 피크, 에너지, 어택 상승 시간, 센트로이드, f01, 모드 피크
  - G2 지표(기획서 6.2절): `crest_factor`, `body_mid_db`, `band_2k_10k_db`, `lf_drop_db`, `hf_drop_db`, `q1_peak_ratio`, `envelope_roughness`
  - G2 지표의 정의는 `experiments/tools/drum_metrics.py`·`strength.py`와 같고, 같은 파일에서 두 쪽 값이 1e-13 안에서 같습니다.
  - G2 지표는 피크의 2%에 처음 닿는 곳부터 잽니다. 100 ms(Q1은 60 ms)보다 짧으면 `null`입니다.
- `compare <target> <reference>`는 두 신호를 각자의 2% 온셋에서 잘라 공통 길이로 맞추고, RMS를 1로 맞춘 뒤 지표 차(target − reference)를 냅니다.
- 계측 합격선: `tests/gates/g2_thresholds.json`(동결됨). 범위 판정의 [p05, p95]는 `tests/gates/g2_split.json`의 보정셋 35파일에서 잰 값입니다.

### 방과 가상 마이크 (G4)

```sh
./target/release/ignd render examples/snare_room_studio.json -o target/studio.wav
# target/studio.wav(Dry), studio.top.wav, studio.bottom.wav, studio.room.wav, studio.mix.wav, studio.manifest.json
```

- 명세에 선택 필드 `room`, `microphones`, `mix`, `instrument.position_m`(윗막 중심, 방 좌표 [m], z 위)을 넣습니다. 없으면 기존 출력과 바이트까지 같습니다.
  - `room`: `preset`(`anechoic`, `recording_studio`, `practice_room`, `cathedral`), `dimensions_m`, `surfaces`(6면 `west/east/south/north/floor/ceiling` 또는 `walls/floor/ceiling`, 값은 흡음률 α 또는 재질 이름), `max_order`, `air_absorption_np_per_m`.
  - `microphones[]`: `id`(영숫자·`_`·`-` 1–32자, `mix` 금지), `position_m`, `direction`, `pattern`(`omni`, `cardioid`, `figure8`).
  - `mix`: 마이크 id → 이득 [dB](−60–24).
  - `microphones[].invert_polarity`: 콘솔의 위상 반전(Ø). 그 마이크의 트랙과 믹스 입력이 부호 반전됩니다.
  - `instrument.head_damping`: `"legacy"`(기본, B0/B1 추정값) 또는 `"literature"`(σ0 20 /s, σ1 5.0e-4 m²/s, 연구용 프리셋과 같은 문헌 시뮬레이션 값). 방이 없어도 씁니다.
- 방은 Image Source Method(Allen & Berkley)로 지정 차수까지 계산합니다. 두 막은 각자 중심의 점 음원이고, 마이크 지향성은 이미지마다 들어오는 방향으로 적용합니다. 후기 잔향·산란·대역별 흡음과 마이크 주파수 응답은 없습니다(manifest 근사 목록).
- 마이크 트랙은 0 dBFS = 2000 Pa(160 dB SPL)이고 Dry와 같은 길이입니다(그 뒤의 잔향은 자름). manifest `recording`에 방(Sabine/Eyring), 음원 좌표, 트랙별 거리·직접음 지연·RIR 감쇠가 있습니다.

### 자동 튜닝 (`hill-climb`)

```sh
./target/release/ignd hill-climb target.json base.spec.json -o tuned.spec.json
```

- 목표 지표 JSON(`diagnose` 지표 → 목표값)을 향해 허용된 악기 물성만 결정론적으로 탐색합니다. 허용 물성은 장력, 러그, 헤드 면밀도, 와이어 장력입니다.
- Guard 1(발산·NaN·클리핑), 2(전환 클릭·DC), 5(물성 범위)를 어긴 후보는 기각하고 직전 명세로 되돌립니다.
- 채택·기각 로그는 `tuned.spec.hill-climb.json`에 남습니다. 형식과 규칙은 `AGENTS.md`에 있습니다.

### 로컬 패드 (`serve`)

```sh
./target/release/ignd serve            # http://127.0.0.1:7878/
./target/release/ignd serve --port 0   # 빈 포트(첫 줄에 주소를 찍음)
```

- 127.0.0.1에만 열립니다. 다른 Host 헤더는 403, JSON이 아닌 POST는 415로 거절합니다. 화면 파일(`studio/`)은 바이너리에 들어 있습니다.
- 화면: **연구용 프리셋 전용**입니다(`research_close_mic`, production). 원형 패드를 클릭하면 그 자리를 칩니다(세기 약 1 / 중 5 / 강 10 m/s, 한 타 약 10 s). 윗막·아랫막 장력, 스트레이너, `--unhinged`를 바꿀 수 있고, 진단 값과 명세 JSON(복사·불러오기)이 보입니다. 불러온 명세에 `head_damping`, 방, 마이크, 믹스가 있으면 빼고 프리셋으로 맞춥니다.
- 8러그(G3): 막(윗막·아랫막)을 고르고 "러그마다 따로 조이기"를 켜면 러그 8개를 슬라이더로 따로 바꿉니다. 막의 장력 슬라이더는 8러그를 같은 비로 옮깁니다. 히트맵은 서버가 렌더와 같은 풀이로 구한 장력장이고, 칸에 마우스를 올리면 그 자리 값이 보입니다.
- 기본 명세(`GET /api/default`): `examples/snare_research_close_mic.json` 그대로입니다(윗막·아랫막 4108.2 N/m, 0.3R, 5 m/s, 0.42 s). 2026-12-15 전의 기본값(문헌 막 손실, 3600/4200 N/m, recording_studio 방·마이크 믹스, draft)은 화면에서 없앴습니다. 서버 API와 `ignd render`는 그런 명세를 계속 받습니다.
- 렌더 중에는 상태 줄에 경과 시간이 보입니다. 같은 종류의 새 요청이 오면 진행 중인 솔버를 32스텝 안에 끊습니다(프리셋에서 수 ms). 끊긴 요청은 409입니다.
- 공간·마이크(G4): **지금 화면에서는 숨겨져 있습니다.** 연구용 프리셋이 `room`/`microphones`를 받지 않기 때문입니다. 코드는 남아 있고, 방 녹음은 `ignd render`와 `/api/render`로 합니다. 아래는 패널이 하던 일입니다. 방 평면도에서 방 프리셋과 치수를 고르고, 스네어와 마이크(top/bottom/room)를 끌어 옮깁니다.
  - top·bottom 마이크는 스네어를 따라가고, 마이크 축은 끌 때마다 막 중심(bottom은 아랫막)을 겨눕니다. 마이크 표에서 지향성, 높이, 믹스 이득을 바꿉니다.
  - 지향성 곡선은 수평으로 들어오는 소리의 이득이고, 점선은 극성이 반대인 쪽입니다. 선택한 마이크로 가는 1차 벽 반사 경로를 겹쳐 볼 수 있습니다.
  - "듣기"에서 Dry, Mix, 마이크별 트랙을 고르면 마지막 패드 렌더의 그 트랙을 재생합니다. 키 연주(프리뷰 캐시)도 같은 듣기 선택을 따릅니다.
- 키(물리 키 위치 `event.code`): 기본은 F/J 안쪽(중심에서 30%), G/H 가장자리(80%), Shift를 누른 채 강타, Alt를 누른 채 약타, S 스트레이너 켜기/끄기입니다.
  - "키맵"에서 프리셋을 고릅니다. 기본(Alt 약타)과 KeyZ 고스트(Z를 누른 채 약타) 두 가지입니다.
  - 키마다 바꾸기·삭제·추가를 할 수 있고, `keymap.json`으로 내보내기·가져오기·기본값 복원을 합니다. 키맵은 브라우저 localStorage에 남습니다.
  - `keymap.json` 형식: `{"version": 1, "name": "...", "bindings": [{"code": "KeyF", "action": "center"}, ...]}`. `action`은 `center`, `edge`, `hard`, `soft`, `strainer`입니다. 모르는 필드, 같은 키 두 번, 모르는 동작은 거부합니다.
  - 키 연주는 프리뷰 캐시를 바로 재생합니다. 캐시는 안쪽(0.3R)·가장자리(0.8R) × 약·중·강 6타이고, 각 0.4 s입니다. 동작 이름 `center`가 안쪽 자리입니다(한가운데는 울림이 가장 짧아 2026-12-15에 옮김). 명세(장력, 스트레이너 등)가 바뀌면 이전 캐시는 바로 버리고, 새 캐시가 올 때까지 키 연주는 패드처럼 렌더합니다.
  - **프리뷰도 production 그대로** 렌더합니다(`/api/render`로 한 타씩 렌더한 것과 바이트까지 같음). 여섯 타가 개발 머신에서 약 13 s 걸리고, 그동안 프리뷰 줄에 경과 시간이 보입니다. 결과를 저장하지 않으므로 화면을 열 때와 설정을 바꿀 때마다 다시 계산합니다. 키 연주는 미리 렌더한 한 타의 재생이라, 겹쳐 쳐도 앞 타가 남은 막을 다시 치는 연타의 물리는 아닙니다.
  - 프리셋이 없는 명세를 `/api/preview-cache`에 직접 보내면 draft 단축 근사로 렌더합니다(6타 약 1.1–1.4 s). 화면은 이 경로를 쓰지 않습니다.
- API:

  | 요청 | 하는 일 |
  |---|---|
  | `GET /api/default` | 기본 명세 |
  | `POST /api/render` | 명세 또는 `{"spec", "unhinged"}`를 받아 WAV(base64), 진단, 통계, 근사 목록을 줍니다. 방이 있으면 `recording`에 마이크 트랙·믹스 WAV가 들어갑니다 |
  | `POST /api/preview-cache` | 6타 프리뷰 |
  | `POST /api/tension-field` | 두 막의 장력장(명세의 격자에서 막 안 노드 `[x, y, T]`, 최소·최대) |
  | `GET /api/room-presets` | 방 프리셋 4종의 치수, 6면 흡음률, 반사 차수, Sabine/Eyring |

  - 잘못된 입력은 400 JSON입니다.
  - 같은 종류의 요청이 밀리면 오래된 요청은 409로 버립니다. 이미 돌기 시작한 솔버는 끝까지 돕니다.

입력은 JSON 하나입니다.

```json
{
  "schema_version": "0.2-g1",
  "mode": "realistic",
  "instrument": {
    "id": "snare-14x5.5",
    "type": "membrane.snare",
    "diameter_m": 0.3556,
    "depth_m": 0.1397,
    "batter": { "tension_n_per_m": 3000.0, "area_density_kg_m2": 0.353 },
    "resonant": { "tension_n_per_m": 3000.0, "area_density_kg_m2": 0.106 },
    "strainer": { "engaged": true, "wire_count": 20, "wire_tension_n": 5.0,
                  "wire_density_kg_m": 0.003, "wire_length_m": 0.33, "preload_m": 0.0 }
  },
  "performance": [
    { "time_s": 0.1, "type": "strike", "position_normalized": [0.0, 0.3], "speed_m_s": 5.0 },
    { "time_s": 0.9, "type": "set_strainer", "engaged": false }
  ],
  "render": { "sample_rate_hz": 48000, "duration_s": 2.5, "quality": "production" }
}
```

## 모델

기본값에 들어 있는 것:

- 윗막과 아랫막: 에너지를 보존하는 2D 유한차분(FDTD), 내부 96 kHz
- 공기: 균일 압력 공동(부피만 봄)
- 와이어: 아랫막에 닿는 1D 현 20줄, 에너지를 보존하는 충돌
- 스틱: 집중 질량과 원판 팁
- 출력(Dry): 자유 음장, 윗막 중심 축상 1 m 음압(Rayleigh 적분, 두 막의 합)

실험 옵션으로만 있는 것(기본은 끔, 켜지 않으면 출력이 비트 단위로 같음):

- 안팎 3차원 공기와 점성 손실, 공기장의 가상 마이크
- 막 손실의 문헌 값, 와이어 끝을 막에 붙이기, 와이어 처짐과 간격 편차
- 장력 변조, 막에 붙인 뮤트젤

없는 것: 쉘·림·후프의 소리, 와이어의 마찰과 코일 형상, 러그별 장력, 방과 마이크의 특성, 림샷. 전체 목록은 렌더마다 나오는 manifest의 `approximations`와 `not_implemented`에 있습니다.

## 연구용 프리셋 (`ignd render`)

```sh
./target/release/ignd render examples/snare_research_close_mic.json -o target/research.wav
```

- `render.preset: "research_close_mic"`을 적으면 막 손실(문헌의 시뮬레이션 값), 안팎 3차원 공기(성긴 8층)와 점성, 가상 근접 마이크의 믹스(윗마이크 − 아랫마이크)로 렌더합니다. 악기의 물성은 바꾸지 않습니다(예제는 두 막 장력을 4108.2 N/m로 적었습니다).
- **게이트 미통과, 연구용**이며 Dry가 아닙니다. manifest의 `preset`, `output.signal`, `approximations`에 그렇게 적힙니다. 0 dBFS = 1000 Pa입니다(기본은 200 Pa).
- 연타, 스트레이너 전환, 예압도 받습니다(연주 엔진). production 품질이어야 합니다. 예압을 주면 manifest에 닫힌 공동의 한계(레버 전환 때 정적 압력)가 적힙니다. 예: `examples/snare_research_roll.json`(2.5초, 약 72초).
- 프리셋을 적지 않으면 기본 경로이고 출력은 이전과 바이트 단위로 같습니다.

## 연구용 구성 듣기

연구용 구성(이름 `Sci`)은 다음과 같습니다. 가장 좋은 의견을 받은 것은 이 구성이 아니라 더 느린 촘촘한 공기의 믹스입니다.

- 두 막 장력 × 1.3694 (촘촘한 공기에서 녹음의 음높이 193 Hz에 맞춘 값. `Sci`의 윗마이크는 조건에 따라 196, 196, 223 Hz)
- 막 손실을 문헌의 시뮬레이션 값으로 (σ0 20 /s, σ1 5e-4 m²/s)
- 성긴 3차원 바깥 공기와 점성 손실, 안쪽은 균일 공동
- 출력은 가상 근접 마이크의 믹스: 윗마이크 − 아랫마이크 (막에서 5 cm)

한 타(0.42초)에 약 12초 걸립니다.

```sh
cargo run --release -p ignd-cli --example g1_ablate Sci_5_0.6   # 5 m/s, r/R 0.6
```

결과는 `target/out/ablate/`에 96 kHz float64 원시 파일로 나옵니다(`_m0` 윗마이크, `_m1` 아랫마이크). WAV로 바꾸려면 numpy가 필요합니다.

```python
import numpy as np, wave
f = lambda p: np.frombuffer(open(p, "rb").read(), "<f8")
x = f("target/out/ablate/Sci_5_0.6_m0.f64") - f("target/out/ablate/Sci_5_0.6_m1.f64")
x = (x / np.abs(x).max() * 0.8 * 32767).astype("<i2")
with wave.open("target/out/research_sci.wav", "wb") as w:
    w.setnchannels(1); w.setsampwidth(2); w.setframerate(96000); w.writeframes(x.tobytes())
```

조건은 `Sci_1_0.3`, `Sci_10_0.3`, `Sci_5_0.6` 셋이 있습니다. 같은 구성에서 안팎 공기를 촘촘한 격자로 푼 `S`는 한 타에 약 2분 걸립니다.

## 지금까지 알아낸 것

1. **와이어는 거의 동시에 돌아와 막을 때립니다.** 그래서 고역이 약 11 ms 간격의 줄무늬가 됩니다. 막의 고역 손실을 문헌 값으로 낮추면 이어진 잡음으로 바뀝니다. 처음 쓴 값은 문헌의 한 값보다 14–45배 컸습니다.
2. **바깥 공기가 몸통을 정합니다.** 공기 부하를 넣으면 가장 큰 봉우리가 245 Hz에서 182 Hz로 내려갑니다.
3. **어디서 듣는지가 재질만큼 중요합니다.** 축상 1 m에서 두 막을 더하면 저음이 지워집니다. 가상 근접 마이크의 믹스는 순서를 섞은 청취 세 판에서 모두 뽑혔습니다(우연 확률 1/27, 한 사람, 촘촘한 공기).
4. **와이어 끝 조건과 줄별 장력 편차는 들리지 않습니다.** 셋 중 다른 하나 찾기 18문항에서 둘 다 세 문항 중 하나도 맞히지 못했습니다(함께 뺀 것은 세 문항 중 하나를 맞혔습니다). 공기 모델의 차이는 모두 구별했습니다. 구별된다는 것은 더 좋다는 뜻이 아닙니다.
5. **"뮤트가 안 된 느낌"은 드럼의 세팅으로 보입니다.** 500–1000 Hz 배음이 처음 참조한 드럼(DRSKit)보다 오래 울리지만, DRSKit은 네 대 중 가장 빨리 죽는 드럼입니다. 다른 세 대(AVL Drumkits)는 연구용 구성보다 더 오래 울리고 촘촘한 공기와는 앞뒤로 섞입니다. 네 대의 범위에서 연구용 구성은 안이고 촘촘한 공기는 한 값이 더 빠릅니다. 그래서 뮤트는 연주자가 고르는 기능으로 두고 새 물리를 더하지 않았습니다.
6. **남은 차이:** 세게 치든 여리게 치든 음색이 거의 같습니다. 어느 등록 기준도 이 세기 의존을 넘지 못했습니다.
7. **세기 의존이 없는 까닭은 모델의 구조입니다.** 비선형 항은 스틱과 와이어의 접촉 둘뿐이고 초기 간격이 0이라, 세게 치는 것이 두 접촉을 단단하게 하는 것과 같습니다(척도 불변). 이를 깨려던 두 가설(윗막의 장력 변조, 와이어의 자중 처짐 80 µm)은 등록 기준으로 기각되어 롤백했습니다.
8. **계측 지표는 귀를 대신하지 못했습니다.** 통과한 검증 세 개가 놓친 7.6 kHz 수치 공진을 귀가 "종소리"로 찾았고, 지표가 0.0 dB 바뀐 안쪽 공기는 귀에 세 문항 모두 구별됐으며, 여섯 기준을 통과한 "프리셋 + 방"은 귀에서 "낙제"였습니다. 지표는 결함 검사로만 씁니다.
9. **길게 남는 "팅"은 와이어가 아니라 막의 배음입니다.** 가장자리 타격의 꼬리에 432 Hz(윗막 (2,1) 모드)와 674 Hz가 남고, 스트레이너를 꺼도 같은 크기입니다(계측. 사용자가 말한 소리와 같은 것인지는 미확인).

읽는 순서는 `docs/paper.md`(주제별 보고서) → `experiments/RESEARCH.md`(한 줄씩의 색인과 청취 평 전체) → `experiments/log.md`(원본 기록: 사전 등록, 결과, 정정을 시간순으로)입니다. 숫자가 다르면 `log.md`가 맞습니다.

## 저장소 구조

| 경로 | 내용 |
|---|---|
| `crates/ignd-core` | 물리 엔진(막, 와이어, 충돌, 공기, 방사, 연주) |
| `crates/ignd-cli` | `ignd` 실행 파일(`serve.rs`는 로컬 패드 서버), `examples/`에 실험 실행기 |
| `studio/` | 로컬 패드 화면(HTML/CSS/JS, 빌드 도구 없음, 바이너리에 내장) |
| `examples/` | 입력 JSON 예제 |
| `docs/paper.md` | 연구 보고서(모델, 방법, 결과, 한계) |
| `experiments/` | 연구 기록, 판정 도구(`tools/`), 검토 문서(`notes/`) |
| `tests/golden` | 기준 출력 |
| `tests/gates` | 게이트 합격선(`g2_thresholds.json`, 동결됨)과 참조 녹음 3분할(`g2_split.json`, 경로·해시만) |
| `i_got_new_drum_prd_v2_8.md` | 기획서 |

`target/out/`(실험 출력과 청취 파일)과 `reference-data/`(참조 녹음)는 저장소에 넣지 않습니다.

## 시험과 재현

```sh
cargo test --release --workspace          # 214 통과, 긴 시험·불합격 기록용 21건은 무시됨
cargo test --release --workspace -- --ignored
```

- 실험: `cargo run --release -p ignd-cli --example <이름>`. 이름과 걸리는 시간은 `experiments/RESEARCH.md`의 "다시 하는 법"에 있습니다.
- 판정 도구: `python3 -I experiments/tools/<이름>.py`. numpy만 필요합니다.
- 실험 규칙: 합격선은 결과를 보기 전에 `log.md`에 등록하고, 실패는 그대로 적고, 결과를 본 뒤에 선을 바꾸지 않습니다. 청취는 순서를 섞고 답을 적은 뒤에 정답을 엽니다.

## 참조 자료

- 참조 녹음: DrumGizmo DRSKit 2.1 (CC-BY-4.0)은 `reference-data/drskit/`에, AVL Drumkits의 스네어 샘플(CC-BY-SA 3.0, `studiorack/avl-drumkits`)은 `reference-data/avl/`에 직접 내려받아 둡니다(저장소에 포함하지 않음).
- A. Torin, B. Hamilton, S. Bilbao, "An energy conserving finite difference scheme for the simulation of collisions in snare drums", DAFx-14 (2014)
- S. Bilbao, A. Torin, V. Chatziioannou, "Numerical modeling of collisions in musical instruments", arXiv:1405.2589
- A. Torin, M. Newton, "Collisions in drum membranes: a preliminary study on a simplified system", ISMA 2014 (막 손실 값의 출처. 저자들이 마일러 막으로 가정해 시뮬레이션에 넣은 값이며 측정값이 아님)

## 라이선스

MIT. `LICENSE`를 보세요.
