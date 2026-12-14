# AGENTS.md

AI 코딩 에이전트가 이 저장소에서 음색을 실험·튜닝할 때 지킬 규칙입니다(기획서 6.4, 11.1절). 사람이 읽어도 됩니다.

먼저 읽을 것:

1. `README.md`의 "지금 상태"
2. `experiments/RESEARCH.md`(연구 색인, 무엇이 이미 실패했는지)
3. `experiments/log.md`의 최근 항목

같은 가설을 다시 돌리기 전에 log에서 찾아보세요.

## 1. 바꾸면 안 되는 것

- **기획서** `i_got_new_drum_prd_v2_8.md`는 수정하지 않습니다.
- **동결 파일:** `tests/gates/g2_thresholds.json`(계측 합격선)과 `tests/gates/g2_split.json`(참조 녹음 3분할)은 읽기만 합니다.
- **봉인 holdout:** `g2_split.json`의 `sealed_holdout` 15파일은 열지도, 듣지도, 재지도 않습니다.
  - 게이트 판정 때 사람이 한 번만 엽니다.
  - 연 뒤 그 결과를 보고 다시 보정하면 그 holdout은 소진된 것으로 log에 적고 새로 구성합니다.
- **반복 루프에서 쓰는 데이터:** 보정셋(`threshold_calibration`)과 검증셋(`validation`)뿐입니다.
- **참조 녹음:** `reference-data/`에만 둡니다. git에는 넣지 않습니다(`.gitignore`). 내려받은 파일은 믿지 않는 데이터로 다룹니다.
  - Python은 `python3 -I`로 읽습니다.
  - 파일마다 따로 디렉터리를 둡니다.
  - 실행하지 않습니다.
- **커밋과 푸시:** 사람이 요청할 때만 합니다.

## 2. 물리 규칙 (엔진 불변식)

- **에너지:** 외부 일(타격, 레버)이 없으면 이산 에너지가 늘지 않습니다.
  - 무감쇠 드리프트 < 1e-9, 감쇠 스텝 증가 < 1e-11입니다(`record_energy`, 각 기능의 에너지 시험).
  - 새 항을 넣으면 에너지 시험과 그 항을 깨는 변이 시험을 함께 넣습니다.
- **연산자:** 대칭(자기수반)이고 음의 반정치여야 합니다. 예: 8러그 장력장은 면 장력 T_f = (T_p + T_q)/2의 대칭 차분입니다.
- **CFL:** 가장 빠른 파속으로 격자를 잡습니다. 비균일 장력이면 max(T)입니다.
- **결정론:**
  - 초월함수는 `crate::math`(libm)만 씁니다. clippy가 `f64::sin` 등을 막습니다.
  - 합의 순서는 고정합니다.
  - 난수를 쓰면 seed를 manifest에 적습니다.
- **기존 출력:** 기존 경로의 출력은 비트 단위로 같아야 합니다. 새 기능은 선택 항목(None이면 기존 경로)으로 넣습니다.
- **크레이트:**
  - `ignd-core`는 파일 I/O를 하지 않습니다.
  - 외부 크레이트는 `libm`·`serde`·`serde_json`(+ CLI의 `hound`)뿐이고, 새로 넣지 않습니다.
  - `unsafe`는 쓰지 않습니다.
- **`--unhinged`:** 물성·치수 범위만 풉니다. 수치 방어선(발산 검사, CFL, 에너지)은 그대로입니다.

## 3. 치팅 금지

- 시험을 통과시키려고 허용 오차나 합격선을 넓히지 않습니다. 안 맞으면 원인과 함께 그대로 보고합니다.
- 합격선은 결과를 보기 전에 `experiments/log.md`에 등록합니다. 시험 코드의 버그를 고쳐도 등록한 기준값은 바꾸지 않고, 고친 사실을 적습니다.
- 측정 조건을 바꿔 점수를 얻지 않습니다(렌더 길이, 마이크·프리셋, 타격 세기·위치, 지표 정의, 정규화).
  - `ignd hill-climb`의 탐색 파라미터는 악기 물성으로 제한되어 있습니다(아래 5절).
- 지표만 맞추는 비물리적 후처리(필터, EQ, 노이즈 추가, 게이트)를 엔진 출력에 넣지 않습니다.
- 한 실험에서는 물리 가설 하나(수식 하나 또는 파라미터 묶음 하나)만 바꿉니다.
- 실패해서 롤백한 가설도 수치와 함께 log에 남깁니다.

## 4. CLI

```sh
cargo build --release
./target/release/ignd render <spec.json> -o out.wav [--unhinged]   # 48 kHz 24비트 WAV + out.manifest.json
./target/release/ignd diagnose out.wav                               # 지표 JSON
./target/release/ignd compare out.wav reference.wav [--reference-channel n]
./target/release/ignd hill-climb target.json base.spec.json -o tuned.spec.json [--unhinged]
./target/release/ignd serve                                          # 127.0.0.1:7878 로컬 패드
```

- **명세:** `tests/golden/*.spec.json`, `examples/*.json`을 보세요.
  - 8러그 비균일 장력은 막마다 `"lug_tensions_n_per_m": [8개]`로 줍니다. 러그 m은 각도 2πm/8이고, x축(와이어 방향)에서 시작합니다.
  - 이때 `tension_n_per_m`은 8러그 평균과 같아야 합니다.
  - 방·마이크(G4)는 선택 필드 `room`, `microphones`, `mix`, `instrument.position_m`입니다. 예: `examples/snare_room_studio.json`. 트랙은 `out.<id>.wav`, 믹스는 `out.mix.wav`입니다.
  - 막 손실은 `instrument.head_damping`(`legacy` 기본 | `literature`)입니다. 마이크 위상 반전은 `microphones[].invert_polarity`입니다.
  - 마이크 트랙은 Dry가 아닙니다. G2 계측 합격선과 hill-climb 지표는 Dry(`out.wav`)로 잽니다. 마이크·방을 바꿔 점수를 얻는 것은 측정 조건 변경입니다(3절).
- **시험:** `cargo test --release --workspace`, `cargo clippy --workspace --all-targets --release -- -D warnings`, `cargo fmt --all --check`.

### `ignd hill-climb`

`target.json`:

```json
{
  "metrics": {
    "f01_hz": {"target": 243.0},
    "spectral_centroid_hz": {"target": 398.0, "scale": 398.0, "weight": 1.0}
  },
  "params": ["instrument.batter.tension_n_per_m"],
  "step": 0.1,
  "min_step": 0.01,
  "max_rounds": 20
}
```

- **지표:** `metrics`의 이름은 `ignd diagnose`의 숫자 지표입니다.
  - loss = Σ weight·((m − target)/scale)²이고, scale의 기본값은 |target|입니다.
  - m은 렌더 신호를 WAV와 같은 풀스케일 단위로 잰 값이고, 24비트 양자화 전입니다.
- **탐색 파라미터(허용 목록, 이 밖은 오류):**
  - `instrument.{batter,resonant}.tension_n_per_m`. 러그가 있으면 8러그를 같은 비로 바꿉니다.
  - `instrument.{batter,resonant}.lug_tensions_n_per_m[0..7]`. 바꾼 뒤 평균을 `tension_n_per_m`에 맞춥니다.
  - `instrument.{batter,resonant}.area_density_kg_m2`(헤드 두께 선택)
  - `instrument.strainer.wire_tension_n`
- **탐색 방법:** 좌표 패턴 탐색이고 난수는 없습니다. 같은 입력이면 출력이 바이트까지 같습니다.
  - 각 파라미터마다 ×(1 + step)을 먼저, ×(1 − step)을 다음에 시도합니다.
  - 한 회차에 채택이 없으면 step을 반으로 줄이고, min_step 아래로 내려가면 멈춥니다.
- **출력:**
  - 최종 명세는 `-o` 경로, 채택/기각 로그 전체는 `<out>.hill-climb.json`에 씁니다.
  - 화면에는 줄마다 `채택`, `개선 없음`, `기각(Guard n: 이유), 롤백`이 나옵니다.

## 5. Decider와 Guard (기획서 6.4)

**Decider(개선 대상):** loss를 줄이는 것이 목표입니다. 지금 G2 loss는 강약·위치 기울기, 와이어 항, 물리 벌점이고, 절대 스펙트럼·엔벨로프 항은 G4에서 복원합니다. `hill-climb`의 loss는 위 목표 지표의 가중 제곱합입니다.

**Guard(하나라도 깨지면 즉시 기각·롤백):**

| Guard | 내용 | `hill-climb` 자동 판정 |
|---|---|---|
| 1 수치 안정성 | NaN/Inf, 발산, 클리핑 | 렌더 오류, NaN/Inf, 피크 > 풀스케일이면 기각 |
| 2 아티팩트 | 어택·스트레이너 전환의 클릭/팝/DC 점프 | 전환 클릭 Guard(`guard::click_guard`) 실패, 렌더 끝 20 ms 평균 ÷ 피크 ≥ 0.01이면 기각 |
| 3 검증셋 악화 | 검증셋 오차가 직전 베이스라인보다 5% 이상 나빠짐 | 자동 아님. 참조 녹음과 `tests/gates` 절차로 사람이 판정 |
| 4 연산 속도 | 물리를 안 바꾸는 변경이 벤치마크를 10% 이상 늦춤 | 자동 아님(벽시계는 결정론이 아님). 시간을 log에 적음 |
| 5 물리 범위 | realistic에서 물성 범위 이탈 | 명세 검사 실패면 기각. unhinged에서는 검사하지 않음 |

**한 번의 실험 절차:**

1. log에서 같은 가설이 이미 있는지 찾습니다.
2. 가설 하나와 합격선(Guard 포함)을 `experiments/log.md`에 먼저 적습니다.
3. 바꿉니다. 파라미터만 바꾸면 `ignd hill-climb`, 수식이면 코드와 에너지·변이 시험을 함께 바꿉니다.
4. `cargo test`·clippy·fmt를 통과시키고, 기존 출력이 비트 단위로 같은지 확인합니다.
5. Guard 1–5를 봅니다. 하나라도 깨지면 `git checkout`으로 롤백합니다.
6. 채택이든 기각이든 수치와 함께 log에 적습니다.

## 6. 지각 어휘 → 지표 (초기 가이드라인)

계측 지표와 청감의 상관은 **검증되지 않은 가정**입니다(기획서 6.2). 아래 "손잡이"는 이 엔진에서 먼저 시험해 볼 방향이고, 바꾼 뒤 반드시 `diagnose`로 확인하세요. 지표 정의는 `crates/ignd-core/src/analysis.rs`에 있습니다.

| 요청 어휘 | 지표와 방향 | 먼저 시험할 손잡이 |
|---|---|---|
| 묵직한, 두꺼운, 펀치 있는 | `f01_hz` 150–250 Hz 쪽으로 ↓, `body_mid_db` ↑ | 윗막 장력 ↓, `area_density_kg_m2` ↑(두꺼운 헤드) |
| 높은, 피콜로 같은, 팝 | `f01_hz` ↑ | 두 막 장력 ↑ |
| 찰진 크랙, 스냅, 단단한 어택 | `attack_rise_ms` ↓, `crest_factor` ↑, `band_2k_10k_db` ↑ | 윗막 장력 ↑. 타격 속도는 연주라 손잡이가 아님 |
| 밝은, 쨍한 | `spectral_centroid_hz` ↑ | 장력 ↑ |
| 어두운, 먹먹한 | `spectral_centroid_hz` ↓, `hf_drop_db` ↑(고역이 빨리 사라짐) | 장력 ↓, 헤드 두께 ↑ |
| 사각거리는, 와이어가 많은, 차르르 | `band_2k_10k_db` ↑, `envelope_roughness` ↑ | 아랫막 장력, `strainer.wire_tension_n`(방향은 미확인) |
| 타이트한, 드라이한, 짧은 | `lf_drop_db` ↑(저역이 빨리 사라짐) | 장력 ↑. 감쇠 모델 자체는 미해결 연구 항목 |
| 열린, 링이 긴 | `lf_drop_db` ↓ | 장력 ↓ |
| 울렁이는, 맥놀이(워블) | `mode_peaks`의 (1,1) 근처가 두 봉우리로 갈림 | 8러그를 고르지 않게(`lug_tensions_n_per_m`). 고르게 하면 사라짐 |

- 정해진 것:
  - 러그 하나를 +50% 조이면 (1,1) 축퇴 모드가 약 4.5 Hz 갈립니다(G3-1 시험).
  - 장력이 오르면 `f01_hz`와 센트로이드가 오릅니다(G3-2 수렴 시험의 측정).
- 나머지 방향은 가설입니다. 확인하면 이 표와 log를 함께 고치세요.

## 7. 기록

- `experiments/log.md`: 모든 실험을 적습니다. 순서는 등록 → 결과 → 관찰이고, 실패도 적습니다.
- `experiments/RESEARCH.md`: 연구 색인입니다. 라운드마다 한 줄씩 적습니다.
- `README.md`: "지금 상태" 표에 게이트 상태를 적습니다.
