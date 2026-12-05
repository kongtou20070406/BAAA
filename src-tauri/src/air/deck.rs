//! 读玩家自己的卡组文件，取出里面的固定翼战机卡。
//!
//! 卡组文件在游戏的存档目录里（`…\LocalLow\SteelBalalaikaStudio\BrokenArrow\Decks\<卡组名>.dek`），
//! 格式与游戏的单位数据表相同：8 字节标记、16 字节初始向量、AES-256-CBC 加密的 JSON。
//! 这里只读文件，不写、不改；对局前选了哪套卡组由游戏日志的 `Deck set to:` 一行给出。

use std::path::{Path, PathBuf};

const MARKER: &[u8; 8] = b"fhk3s0g3";
/// 游戏用于本地数据文件的固定密钥（BA-Units 公开的同一把）。
const KEY: &[u8; 32] = b"09234237536700238099172758697347";

/// 卡组里的一张战机卡。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub unit_id: i64,
    pub option_ids: Vec<i64>,
    pub count: u32,
}

/// 卡组目录。取不到用户目录时返回 `None`。
pub fn decks_dir() -> Option<PathBuf> {
    let profile = std::env::var_os("USERPROFILE")?;
    Some(
        PathBuf::from(profile)
            .join("AppData")
            .join("LocalLow")
            .join("SteelBalalaikaStudio")
            .join("BrokenArrow")
            .join("Decks"),
    )
}

/// 读一套卡组的战机卡。文件不存在、解不开或结构不认识时返回 `None`。
pub fn read_aircraft(dir: &Path, deck_name: &str) -> Option<Vec<Card>> {
    // 卡组名来自日志，只当作文件名用：带路径分隔符的名字不可能是卡组文件。
    if deck_name.is_empty() || deck_name.contains(['/', '\\', ':']) || deck_name.contains("..") {
        return None;
    }
    let bytes = std::fs::read(dir.join(format!("{deck_name}.dek"))).ok()?;
    aircraft(&decrypt(&bytes)?)
}

/// 从解密后的卡组 JSON 里取战机卡。
pub fn aircraft(json: &[u8]) -> Option<Vec<Card>> {
    let deck: serde_json::Value = serde_json::from_slice(json).ok()?;
    let slots = deck.get("set2")?.get("Aircrafts")?.as_array()?;
    Some(
        slots
            .iter()
            .filter_map(|slot| {
                let unit_id = slot.get("unitId")?.as_i64()?;
                let option_ids = slot
                    .get("modList")
                    .and_then(|m| m.as_array())
                    .map(|mods| {
                        mods.iter()
                            .filter_map(|m| m.get("optId")?.as_i64())
                            .collect()
                    })
                    .unwrap_or_default();
                let count = slot
                    .get("count")
                    .and_then(|c| c.as_u64())
                    .unwrap_or(1)
                    .clamp(1, 99) as u32;
                Some(Card {
                    unit_id,
                    option_ids,
                    count,
                })
            })
            .collect(),
    )
}

/// 解开一个数据文件：校验标记，按 AES-256-CBC 解密并去掉 PKCS#7 填充。
pub fn decrypt(file: &[u8]) -> Option<Vec<u8>> {
    let body = file.strip_prefix(MARKER)?;
    if body.len() < 32 || body.len() % 16 != 0 {
        return None;
    }
    let (iv, cipher) = body.split_at(16);
    let keys = aes::expand_key(KEY);
    let mut previous: [u8; 16] = iv.try_into().ok()?;
    let mut plain = Vec::with_capacity(cipher.len());
    for chunk in cipher.chunks_exact(16) {
        let block: [u8; 16] = chunk.try_into().ok()?;
        let mut out = aes::decrypt_block(&keys, block);
        for (byte, prev) in out.iter_mut().zip(previous) {
            *byte ^= prev;
        }
        plain.extend_from_slice(&out);
        previous = block;
    }
    let pad = usize::from(*plain.last()?);
    if pad == 0
        || pad > 16
        || !plain[plain.len() - pad..]
            .iter()
            .all(|&b| usize::from(b) == pad)
    {
        return None;
    }
    plain.truncate(plain.len() - pad);
    Some(plain)
}

/// AES-256 的解密方向（FIPS-197）。只为读本地数据文件，不追求速度，也不用于任何需要保密的场合。
mod aes {
    const ROUNDS: usize = 14;

    fn xtime(x: u8) -> u8 {
        (x << 1) ^ if x & 0x80 != 0 { 0x1b } else { 0 }
    }

    fn mul(mut a: u8, mut b: u8) -> u8 {
        let mut out = 0;
        while b != 0 {
            if b & 1 != 0 {
                out ^= a;
            }
            a = xtime(a);
            b >>= 1;
        }
        out
    }

    /// S 盒及其逆：有限域求逆后做仿射变换。
    fn boxes() -> ([u8; 256], [u8; 256]) {
        let (mut sbox, mut inverse) = ([0u8; 256], [0u8; 256]);
        for value in 0..=255u8 {
            let inv = (1..=255u8).find(|&c| mul(value, c) == 1).unwrap_or(0);
            let mut s = inv;
            for shift in 1..5 {
                s ^= inv.rotate_left(shift);
            }
            s ^= 0x63;
            sbox[usize::from(value)] = s;
            inverse[usize::from(s)] = value;
        }
        (sbox, inverse)
    }

    pub struct Keys {
        round: [[u8; 16]; ROUNDS + 1],
        inverse: [u8; 256],
    }

    pub fn expand_key(key: &[u8; 32]) -> Keys {
        let (sbox, inverse) = boxes();
        let mut words = [[0u8; 4]; 4 * (ROUNDS + 1)];
        for (word, bytes) in words.iter_mut().zip(key.chunks_exact(4)) {
            word.copy_from_slice(bytes);
        }
        let mut rcon = 1u8;
        for i in 8..words.len() {
            let mut temp = words[i - 1];
            if i % 8 == 0 {
                temp.rotate_left(1);
                for byte in &mut temp {
                    *byte = sbox[usize::from(*byte)];
                }
                temp[0] ^= rcon;
                rcon = xtime(rcon);
            } else if i % 8 == 4 {
                for byte in &mut temp {
                    *byte = sbox[usize::from(*byte)];
                }
            }
            let before = words[i - 8];
            for ((byte, old), t) in words[i].iter_mut().zip(before).zip(temp) {
                *byte = old ^ t;
            }
        }
        let mut round = [[0u8; 16]; ROUNDS + 1];
        for (r, key) in round.iter_mut().enumerate() {
            for c in 0..4 {
                key[4 * c..4 * c + 4].copy_from_slice(&words[4 * r + c]);
            }
        }
        Keys { round, inverse }
    }

    pub fn decrypt_block(keys: &Keys, mut state: [u8; 16]) -> [u8; 16] {
        let add = |state: &mut [u8; 16], key: &[u8; 16]| {
            for (byte, k) in state.iter_mut().zip(key) {
                *byte ^= k;
            }
        };
        add(&mut state, &keys.round[ROUNDS]);
        for round in (0..ROUNDS).rev() {
            // 逆行移位：第 r 行右移 r 格（状态按列存放）。
            let old = state;
            for column in 0..4 {
                for row in 0..4 {
                    state[4 * ((column + row) % 4) + row] = old[4 * column + row];
                }
            }
            for byte in &mut state {
                *byte = keys.inverse[usize::from(*byte)];
            }
            add(&mut state, &keys.round[round]);
            if round != 0 {
                for column in state.chunks_exact_mut(4) {
                    let [a, b, c, d] = [column[0], column[1], column[2], column[3]];
                    column[0] = mul(a, 14) ^ mul(b, 11) ^ mul(c, 13) ^ mul(d, 9);
                    column[1] = mul(a, 9) ^ mul(b, 14) ^ mul(c, 11) ^ mul(d, 13);
                    column[2] = mul(a, 13) ^ mul(b, 9) ^ mul(c, 14) ^ mul(d, 11);
                    column[3] = mul(a, 11) ^ mul(b, 13) ^ mul(c, 9) ^ mul(d, 14);
                }
            }
        }
        state
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// FIPS-197 附录 C.3 的 AES-256 示例。
        #[test]
        fn decrypts_the_standard_test_vector() {
            let key: [u8; 32] = std::array::from_fn(|i| i as u8);
            let cipher = [
                0x8e, 0xa2, 0xb7, 0xca, 0x51, 0x67, 0x45, 0xbf, 0xea, 0xfc, 0x49, 0x90, 0x4b, 0x49,
                0x60, 0x89,
            ];
            let plain: [u8; 16] = std::array::from_fn(|i| (i as u8) * 0x11);
            assert_eq!(decrypt_block(&expand_key(&key), cipher), plain);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 用游戏的方式加密的一套虚构卡组：两张战机卡和一个空槽位。
    const SAMPLE: &[u8] = include_bytes!("fixtures/sample.dek");

    #[test]
    fn reads_the_aircraft_cards_of_a_deck_file() {
        let json = decrypt(SAMPLE).expect("解密示例卡组");
        assert!(json.starts_with(b"{"));
        assert_eq!(
            aircraft(&json),
            Some(vec![
                Card {
                    unit_id: 315,
                    option_ids: vec![1381, 1366, 3089, 1371],
                    count: 1
                },
                Card {
                    unit_id: 169,
                    option_ids: vec![1129, 1118, 1999],
                    count: 2
                },
            ])
        );
    }

    #[test]
    fn damaged_or_foreign_files_are_rejected() {
        assert_eq!(decrypt(b"not a deck"), None);
        let mut broken = SAMPLE.to_vec();
        let last = broken.len() - 1;
        broken[last] ^= 0x55;
        assert!(decrypt(&broken).and_then(|json| aircraft(&json)).is_none());
        assert_eq!(aircraft(br#"{"set2":{}}"#), None);
    }

    #[test]
    fn deck_names_are_only_ever_used_as_file_names() {
        let dir = std::env::temp_dir();
        for name in ["", "..\\secret", "a/b", "C:evil", "x..y"] {
            assert_eq!(read_aircraft(&dir, name), None, "{name}");
        }
    }
}
