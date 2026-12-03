# Hiệu ứng trạng thái kiểu JX1: kiểm kê và thiết kế

Tài liệu thiết kế, chưa có code nào triển khai. Hiện trạng đối chiếu với server master `62b50d7b`; đường dẫn không ghi repo là của rust-ro-server. Mọi con số thiết kế đều là **[GUESS]** (chưa có nguồn) và phải nằm trong config.

## A. Kiểm kê hiện trạng (master `62b50d7b`)

Kết luận chung: **server chưa có cơ chế hiệu ứng trạng thái nào chạy thật.** Có enum, có parse bonus từ item script, có config rAthena, nhưng không có chỗ gán hiệu ứng lên mục tiêu, không có thời gian/tick, không chặn di chuyển/đánh/skill. Client đã hiển thị được phần lớn (opt1/opt2, icon EFST) nếu server gửi packet.

| Hiệu ứng | Server | Client | Đánh giá | Chỗ liên quan |
|---|---|---|---|---|
| Choáng (Stun) | enum có, không áp dụng | overlay sao trên đầu (opt1=3) | Thiếu (server) | `lib/models/src/enums/status.rs` `StatusEffect::Stun`; `lib/game/src/ailment.rs` (rust-ro-client) |
| Làm chậm (Slow) | chỉ có buff tự thân `SpeedPercentage`; không gán được cho mục tiêu | icon `DecAgi` | Một phần | `lib/models/src/enums/bonus.rs` `SpeedPercentage`; `server/src/server/service/server_service.rs` chỉ merge bonus vào **người dùng skill** |
| Đóng băng (Freeze) | enum có, không áp dụng | khối băng + khoá động tác (opt1=2) | Thiếu (server) | `StatusEffect::Freeze` |
| Trúng độc (Poison) | enum có, không có DoT | tint độc (opt2=0x1) | Thiếu (server) | `StatusEffect::Poisoned` |
| Bỏng (Burn) | enum có, không có DoT | chưa có hình | Thiếu | `StatusEffect::Burning` |
| Đẩy lùi (Knockback) | config skill có `knockback`, `knockbackPerLevel`, `knockbackRangePerLevel` (parse nhưng không dùng); bonus `bNoKnockback` parse | chưa nhận packet đẩy lùi | Thiếu | `lib/configuration/src/configuration.rs:319`; `server/src/server/script/bonus.rs` `bnoknockback`; packets_db chưa có `ZC_STOPMOVE` |
| Trói / định thân (Root) | không có | có cờ `entity.rooted` (đang chỉ dùng cho BladeStop), icon `Anklesnare` | Thiếu (server), client một phần | `client/src/events/mod.rs` (rust-ro-client, BladeStop) |
| Câm / khoá skill (Silence) | enum có, không chặn skill | tint (opt2=0x4) | Thiếu (server) | `StatusEffect::Silence` |
| Hỗn loạn (Confuse) | enum có, không áp dụng | tint (opt2=0x8) | Thiếu (server) | `StatusEffect::Confuse` |
| Bùa trừ kháng | bonus `ResistanceDamageFromElementPercentage`, `ResistanceToStatusPercentage` chỉ từ đồ/buff tự thân | icon theo EFST | Thiếu đường gán debuff lên mục tiêu | `lib/models/src/enums/bonus.rs` |
| Bùa giảm thuộc tính (tốc chạy, tốc đánh, chính xác, né, phòng thủ) | bonus `SpeedPercentage`, `AspdPercentage`, `Hit`, `Flee`, `Def` có, chỉ áp dụng cho bản thân | icon theo EFST | Thiếu đường gán debuff lên mục tiêu | như trên |
| Suy yếu (Weaken, giảm sát thương gây ra) | không có | không có icon | Thiếu | — |
| Xác suất gây hiệu ứng | `bAddEff`/`bAddEff2`/`bAddEffWhenHit` parse thành `ChanceToInflictStatus*`, không ai đọc; skill `_inflict_status_effect_to_target` mặc định trả `vec![]`, 28 chỗ override sinh sẵn có trả hiệu ứng nhưng không nơi nào gọi; `SkillUsed.effects` luôn rỗng | — | Thiếu | `server/src/server/script/bonus.rs` ~373–398; `lib/skills/src/lib.rs` ~433; `server/src/server/service/skill_service.rs` (`effects: vec![]`) |
| Ngủ, Hoá đá, Nguyền, Mù, Chảy máu, Coma, phá/lột đồ | enum + config rAthena | có hình | Giữ nguyên, **không dùng** trong thiết kế JX | `config/status_effect.json` (DB rAthena, chưa được nạp) |

Lỗi phát hiện kèm (sửa ở issue code): `baddeffwhenhit` đang map sang `ChanceToInflictStatusOnAttackPercentage` (phải là "khi bị đánh"). Mob chưa có `temporary_bonuses` nên chưa nhận được debuff.

## B. Nguyên tắc thiết kế
1. Giữ engine RO: tái dùng `StatusEffect` cũ cho hiệu ứng tương đương (giữ id), chỉ thêm biến thể mới cho Slow, Root, Weaken. opt1/opt2/EFST gửi theo chuẩn RO để client hiện có dùng được.
2. Mọi số nằm trong config mới `config/status_effect_jx1.json` (schema ở mục E). Không hard-code.
3. Ngũ hành theo ro-jx1-conversion: Thủy=Water, Thổ=Earth, Hỏa=Fire, Mộc=Wind, Kim=Neutral. Tương khắc: Kim khắc Mộc, Mộc khắc Thổ, Thổ khắc Thủy, Thủy khắc Hỏa, Hỏa khắc Kim.
4. "Kiếm Thế" chỉ là tham chiếu phong cách; tên và số là của dự án, đều [GUESS].

## C. Bảng hiệu ứng (mỗi ngũ hành có một hiệu ứng riêng, cộng các hiệu ứng khống chế)

Ký hiệu: `rate` = tỉ lệ gốc (%) khi nguồn không tự ghi tỉ lệ; `dur` = thời gian gốc (ms); `min/max` = giới hạn thời gian sau công thức; `immune` = miễn cùng hiệu ứng sau khi hết (ms); trạng thái: NM = không di chuyển, NA = không đánh thường, NC = không dùng skill.

| Hiệu ứng | Ngũ hành / loại | Tác dụng | rate | dur | min/max | immune | Boss | Cộng dồn | Cách giải |
|---|---|---|---|---|---|---|---|---|---|
| Choáng | Thổ | NM+NA+NC, ngắt cast đang niệm | 5 | 1500 | 500/3000 | 3000 | miễn | làm mới: thời gian = max(còn lại, mới) | hết giờ; skill/vật phẩm giải khống chế |
| Làm chậm | Thủy | tốc chạy −30%, tốc đánh −10% | 5 | 3000 | 1000/6000 | 0 | x0.5 thời gian | lấy mức mạnh nhất, làm mới thời gian | hết giờ; giải |
| Đóng băng | Thủy (chỉ skill) | NM+NA+NC; bị đánh hệ Hỏa thì vỡ ngay | 0 | 2000 | 500/4000 | 4000 | miễn | làm mới (max) | hết giờ; trúng đòn Hỏa; giải |
| Trúng độc | Mộc | DoT mỗi 1000 ms, sát thương/tick = `magnitude` của nguồn; được phép giết | 5 | 5000 | 2000/10000 | 0 | x0.5 thời gian | không cộng; lấy tick mạnh hơn, làm mới thời gian | hết giờ; Giải độc (item/skill) |
| Bỏng | Hỏa | DoT mỗi 1000 ms, `magnitude`/tick; được phép giết | 5 | 4000 | 2000/8000 | 0 | x0.5 thời gian | như Trúng độc | hết giờ; giải |
| Suy yếu | Kim (chỉ skill/item, đòn thường hệ Kim không gây) | sát thương gây ra −20% | 0 | 4000 | 1000/8000 | 0 | x0.5 thời gian | lấy mức mạnh nhất, làm mới | hết giờ; giải |
| Trói (định thân) | khống chế | NM (vẫn đánh/skill được) | 0 | 2000 | 500/4000 | 2000 | miễn | làm mới (max) | hết giờ; giải khống chế |
| Câm | khống chế | NC | 0 | 2000 | 500/4000 | 3000 | miễn | làm mới (max) | hết giờ; giải |
| Hỗn loạn | khống chế | di chuyển đi hướng ngẫu nhiên, không chọn được mục tiêu đánh thường | 0 | 2000 | 500/4000 | 4000 | miễn | làm mới (max) | hết giờ; giải |
| Đẩy lùi | tức thời | đẩy mục tiêu `cells` ô theo hướng người đánh → mục tiêu; dừng ở ô cuối đi được; ngắt di chuyển, không ngắt cast | skill tự ghi (thường 100) | — | `cells` 1..5 | 0 | miễn | — | bonus `bNoKnockback` miễn |
| Bùa trừ kháng | debuff | kháng ngũ hành chỉ định −`magnitude` điểm %, kháng hiệu ứng −`magnitude2` % | skill tự ghi | 8000 | 2000/15000 | 0 | x0.5 thời gian | cùng nguồn: làm mới; khác nguồn: cộng, tổng tối đa −50 | hết giờ; giải bùa |
| Bùa giảm thuộc tính | debuff | tốc chạy / tốc đánh / chính xác / né / phòng thủ −`magnitude` % (mỗi bùa 1 thuộc tính) | skill tự ghi | 8000 | 2000/15000 | 0 | x0.5 thời gian | như trên, tổng mỗi thuộc tính tối đa −50% | hết giờ; giải bùa |

Ưu tiên khi chồng nhau: các trạng thái NM/NA/NC là hợp (OR) của mọi hiệu ứng đang có; mỗi hiệu ứng tự hết theo giờ riêng. Chết, đổi map bằng warp, đăng xuất: xoá hết hiệu ứng xấu. "Giải khống chế" xoá Choáng, Trói, Câm, Hỗn loạn, Đóng băng; "Giải bùa" xoá debuff; "Giải độc" xoá Trúng độc, Bỏng.

## D. Công thức

**Tỉ lệ dính** (tính một lần mỗi đòn trúng, mỗi hiệu ứng riêng; RNG tiêm vào để test tất định):

```
P = rate_nguồn
    × (1 + tăng_tỉ_lệ_người_đánh/100)
    × hệ_số_cấp
    × hệ_số_ngũ_hành
    × 100 / (100 + kháng_mục_tiêu)
P = clamp(P, 0, p_max)          p_max = 75 (nguồn có cờ "guaranteed" thì 100)

hệ_số_cấp      = clamp(1 + (cấp_đánh − cấp_bị_đánh) × 0.02, 0.5, 1.5)
hệ_số_ngũ_hành = 1.25 nếu ngũ hành đòn đánh khắc ngũ hành mục tiêu,
                 0.75 nếu bị khắc, còn lại 1.0
kháng_mục_tiêu = kháng ngũ hành tương ứng của hiệu ứng (điểm, ≥0)
                 + kháng hiệu ứng riêng (`ResistanceToStatusPercentage`, ×100 về điểm)
                 − giảm kháng từ bùa trừ kháng; sàn 0
```

> **Cần chốt trước việc 1 (mục F):** code hiện lưu `ResistanceToStatusPercentage` theo điểm % sẵn (`bResEff,Eff_Poison,5000` → 50, xem `server/src/server/script/bonus.rs` `breseff`), nên bước "×100 về điểm" trong công thức trên có thể thừa. Công thức giữ nguyên theo spec cho đến khi RO Architect quyết định.

Khống chế (Choáng, Đóng băng, Trói, Câm, Hỗn loạn, Đẩy lùi) lên boss: P = 0. Đang trong thời gian `immune` của chính hiệu ứng đó: P = 0.

Ví dụ: rate 20, không tăng tỉ lệ, cùng cấp, khắc (×1.25), kháng 50 → 20 × 1.25 × 100/150 = 16.7 %.

**Thời gian:**
```
D = dur_nguồn (hoặc dur bảng C) × (1 + tăng_thời_gian_người_đánh/100)
    × 100 / (100 + giảm_thời_gian_mục_tiêu)
    × (0.7 nếu PvP)  × (0.5 nếu boss và hiệu ứng không bị miễn)
D = clamp(D, min, max) theo bảng C
```

**DoT:** tick đầu sau 1000 ms kể từ lúc dính; số tick = floor(D / 1000); sát thương/tick = `magnitude` của nguồn (skill ghi theo cấp; item/ngũ hành đòn thường: 3 % sát thương của đòn gây ra, tối thiểu 1). DoT không gây ngắt cast, không gây damage motion.

**Nguồn tạo:**
| Nguồn | Cách khai báo | Ghi chú |
|---|---|---|
| Skill | trường mới `statusOnHit` theo cấp trong config skill: `[{effect, rate, duration, magnitude, magnitude2, cells, guaranteed}]` | thay cho stub `_inflict_status_effect_to_target` |
| Đòn thường có ngũ hành (vũ khí/ngọc có thuộc tính khác Kim) | tự động hiệu ứng ngũ hành của nó với `rate` bảng C | Kim không gây |
| Item script | `bAddEff`, `bAddEff2`, `bAddEffWhenHit` sẵn có (tỉ lệ RO /100) | sửa map `bAddEffWhenHit` |
| Quái | skill của quái dùng chung `statusOnHit`; đòn thường của quái theo ngũ hành như người chơi | |
| Kháng/giảm thời gian | `bResEff` sẵn có; bonus mới `StatusDurationReductionPercentage(effect)` và `StatusRateBonusPercentage(effect)` | |

## E. Schema config đề xuất (file thật tạo ở issue code)

```json
{
  "pMax": 75,
  "pGuaranteed": 100,
  "levelFactorPerLevel": 0.02,
  "levelFactorMin": 0.5,
  "levelFactorMax": 1.5,
  "elementCounterBonus": 1.25,
  "elementCounteredMalus": 0.75,
  "pvpDurationFactor": 0.7,
  "bossDurationFactor": 0.5,
  "dotTickMs": 1000,
  "dotOnHitDamagePercent": 3,
  "debuffStackCapPercent": 50,
  "effects": {
    "Stun":     {"element": "Earth", "rate": 5, "duration": 1500, "min": 500,  "max": 3000,  "immune": 3000, "bossImmune": true},
    "Slow":     {"element": "Water", "rate": 5, "duration": 3000, "min": 1000, "max": 6000,  "immune": 0,    "bossImmune": false, "speedPercent": -30, "aspdPercent": -10},
    "Freeze":   {"element": "Water", "rate": 0, "duration": 2000, "min": 500,  "max": 4000,  "immune": 4000, "bossImmune": true, "breakOnElement": "Fire"},
    "Poisoned": {"element": "Wind",  "rate": 5, "duration": 5000, "min": 2000, "max": 10000, "immune": 0,    "bossImmune": false, "canKill": true},
    "Burning":  {"element": "Fire",  "rate": 5, "duration": 4000, "min": 2000, "max": 8000,  "immune": 0,    "bossImmune": false, "canKill": true},
    "Weaken":   {"element": "Neutral","rate": 0, "duration": 4000, "min": 1000, "max": 8000, "immune": 0,    "bossImmune": false, "damagePercent": -20},
    "Root":     {"rate": 0, "duration": 2000, "min": 500, "max": 4000,  "immune": 2000, "bossImmune": true},
    "Silence":  {"rate": 0, "duration": 2000, "min": 500, "max": 4000,  "immune": 3000, "bossImmune": true},
    "Confuse":  {"rate": 0, "duration": 2000, "min": 500, "max": 4000,  "immune": 4000, "bossImmune": true},
    "Knockback":{"maxCells": 5, "bossImmune": true},
    "ResistDown":{"duration": 8000, "min": 2000, "max": 15000, "bossImmune": false},
    "StatDown": {"duration": 8000, "min": 2000, "max": 15000, "bossImmune": false}
  }
}
```

## F. Danh sách việc code (để RO Architect tách issue sau khi doc merge)

| # | Việc | Repo | Risk | Phụ thuộc |
|---|---|---|---|---|
| 1 | Nạp `config/status_effect_jx1.json` (lib/configuration) + hàm thuần tính P và D (mục D), RNG tiêm vào | server | T1 | — |
| 2 | Kho hiệu ứng đang có trên Character và Mob (effect, bắt đầu, kết thúc, magnitude, nguồn, tick kế), áp/làm mới/hết hạn/miễn nhiễm trong game loop và map instance loop; chặn NM/NA/NC ở movement, attack, skill; ngắt cast khi Choáng/Đóng băng/Câm | server | T1-C | 1 |
| 3 | Gán hiệu ứng từ nguồn: `statusOnHit` của skill (thay `effects: vec![]`), `bAddEff*` (sửa map `bAddEffWhenHit`), ngũ hành đòn thường, skill quái; đường gán debuff (`TemporaryStatusBonuses`) lên mục tiêu, thêm temporary bonus cho Mob; bonus mới `StatusDurationReductionPercentage`, `StatusRateBonusPercentage` | server | T1 | 2 |
| 4 | DoT Trúng độc/Bỏng qua pipeline Damage, cờ `canKill` | server | T1 | 2 |
| 5 | Packet: gửi `ZC_STATE_CHANGE` (opt1/opt2) và `ZC_MSG_STATE_CHANGE` (EFST) khi dính/hết; thêm `ZC_STOPMOVE` (0x0088, id gốc RO, không đánh số lại) vào packets_db cho Đẩy lùi | server + client | T1 | 2 |
| 6 | Đẩy lùi: tính ô đích theo hướng, kiểm ô đi được, cập nhật vị trí, broadcast `ZC_STOPMOVE`; `bNoKnockback` và boss miễn | server + client | T1 | 5 |
| 7 | Client: Trói dùng `entity.rooted` từ EFST `Anklesnare`; hình cho Bỏng, Suy yếu, Làm chậm (icon/tint); text tiếng Việt cho icon | client | T1 | 5 |
