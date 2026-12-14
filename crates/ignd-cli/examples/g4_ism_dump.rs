//! G4-1 시험 5: ISM의 이미지(지연, 진폭), RIR, Sabine/Eyring을 JSON으로 낸다. 독립 오라클
//! `experiments/tools/ism_oracle.py`가 다른 표기(Allen & Berkley의 p, m)로 다시 계산해 비교한다.
//!
//! cargo run --release -p ignd-cli --example g4_ism_dump > target/g4_ism.json
//! python3 -I experiments/tools/ism_oracle.py target/g4_ism.json
use ignd_core::room::{image_arrival, rir, RirOptions, Room, AIR_ABSORPTION_NP_PER_M, SINC_HALF};
use serde_json::json;

fn main() {
    let fs = 48_000.0;
    let cases = [
        (
            [7.0, 5.0, 3.2],
            [0.1, 0.2, 0.3, 0.45, 0.6, 0.75],
            3,
            [2.0, 3.0, 1.5],
            [5.0, 4.0, 1.2],
        ),
        (
            [4.3, 3.7, 2.9],
            [0.05, 0.5, 0.15, 0.9, 0.25, 0.02],
            3,
            [0.8, 2.9, 0.6],
            [3.1, 0.7, 2.2],
        ),
    ];
    let omni = |_: [f64; 3]| 1.0;
    let mut out = Vec::new();
    for (dims, alpha, order, src, mic) in cases {
        let room = Room {
            dimensions_m: dims,
            alpha,
            max_order: order,
            air_absorption_np_per_m: AIR_ABSORPTION_NP_PER_M,
        };
        let opts = RirOptions::green(fs);
        let images: Vec<[f64; 2]> = room
            .images(src)
            .iter()
            .map(|im| {
                let (t, a) = image_arrival(&room, im, mic, &omni, &opts);
                [t, a]
            })
            .collect();
        let r = rir(&room, src, mic, &omni, &opts);
        out.push(json!({
            "dimensions_m": dims, "alpha": alpha, "max_order": order, "source": src, "mic": mic,
            "air_np_per_m": AIR_ABSORPTION_NP_PER_M, "fs": fs, "sinc_half": SINC_HALF,
            "sound_speed": ignd_core::radiation::SOUND_SPEED,
            "images": images, "lead": r.lead, "rir": r.h,
            "sabine_s": room.sabine_rt60_s(), "eyring_s": room.eyring_rt60_s(),
        }));
    }
    println!("{}", serde_json::to_string(&out).unwrap());
}
