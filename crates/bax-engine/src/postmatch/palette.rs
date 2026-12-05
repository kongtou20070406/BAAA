//! 与 TypeScript 绑定一起导出静态色表，桌面和浏览器预览共用。
use bax_core::report::UnitClass;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn composition_color(class: UnitClass) -> [u8; 3] {
    let rgb: u32 = match class {
        UnitClass::Recon => 0xc98500,
        UnitClass::Infantry => 0x199e70,
        UnitClass::Tank => 0x3987e5,
        UnitClass::Ifv => 0xd95926,
        UnitClass::Transport => 0x8398ad,
        UnitClass::Supply => 0xb3a184,
        UnitClass::AirDefense => 0x0ca30c,
        UnitClass::Artillery => 0xd55181,
        UnitClass::Helicopter => 0x9085e9,
        UnitClass::Jet => 0xe66767,
        UnitClass::Other => 0x5b636d,
    };
    let [_, r, g, b] = rgb.to_be_bytes();
    [r, g, b]
}

fn deployment_fill(base: [u8; 3]) -> [u8; 3] {
    let [r, g, b] = base.map(f64::from);
    let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    // 大面积色块压暗灰阶，并保留 61% 的色差，让白字和兵种色相都清晰。
    base.map(|v| {
        (luma - 47.0 + 0.61 * (f64::from(v) - luma))
            .clamp(0.0, 255.0)
            .round() as u8
    })
}

fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

#[test]
fn export_bindings_unit_class_palette() {
    let mut palette = BTreeMap::new();
    for class in UnitClass::ALL {
        let base = composition_color(class);
        let colors = serde_json::json!({
            "composition": hex(base),
            "deployment": hex(deployment_fill(base)),
        });
        palette.insert(class, colors);
    }
    let output = PathBuf::from(env!("TS_RS_EXPORT_DIR")).join("UnitClassPalette.json");
    let json = serde_json::to_string_pretty(&palette).expect("兵种色表");
    std::fs::write(output, json + "\n").expect("导出兵种色表");
}
