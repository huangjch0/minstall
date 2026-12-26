//! 安装文件类型识别：按文件内容区分表盘与 Vela 快应用。
//!
//! 不能只看扩展名：应用包未必以 `.rpk` 结尾，Android SAF 选择器返回的
//! 路径也可能不带扩展名。此前这类文件会被误判为表盘，进而在读取表盘
//! ID 时报「头部 magic 应为 5A A5」。这里以内容为准：
//! - 头部 magic 为 `5A A5` → 表盘，解析其 ID；
//! - 否则按 RPK（ZIP + manifest.json）解析，成功 → 快应用；
//! - 两者都不是 → 明确报错，而不是误报成表盘问题。

use crate::ble::errors::BleError;
use crate::protocol::quickapp::{self, QuickAppInfo};
use crate::protocol::watchface;

#[derive(Debug, Clone, PartialEq)]
pub enum InstallFile {
    Watchface { id: String },
    QuickApp { info: QuickAppInfo },
}

/// 表盘 bin 头部 magic（协议笔记 6 节）。
const WATCHFACE_MAGIC: [u8; 2] = [0x5A, 0xA5];

pub fn classify(data: &[u8]) -> Result<InstallFile, BleError> {
    if data.len() >= WATCHFACE_MAGIC.len() && data[..2] == WATCHFACE_MAGIC {
        let id = watchface::parse_watchface_id(data)?;
        return Ok(InstallFile::Watchface { id });
    }
    match quickapp::parse_rpk(data) {
        Ok(info) => Ok(InstallFile::QuickApp { info }),
        Err(error) => Err(BleError::FileError(format!(
            "无法识别的安装文件：不是表盘（头部 magic 应为 5A A5），\
             也不是有效的 Vela 快应用 RPK（{error}）"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write};

    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    use super::{classify, InstallFile};

    fn fake_watchface(id: &str) -> Vec<u8> {
        let mut data = vec![0u8; 0x100];
        data[0] = 0x5A;
        data[1] = 0xA5;
        data[0x28..0x28 + id.len()].copy_from_slice(id.as_bytes());
        data
    }

    fn fake_rpk() -> Vec<u8> {
        let manifest = r#"{
            "package": "com.example.app",
            "name": "Example",
            "versionName": "1.0.0",
            "versionCode": 1,
            "deviceTypeList": ["watch"]
        }"#;
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        writer
            .start_file(
                "manifest.json",
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )
            .unwrap();
        writer.write_all(manifest.as_bytes()).unwrap();
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn classifies_watchface_by_magic() {
        assert_eq!(
            classify(&fake_watchface("12345")).unwrap(),
            InstallFile::Watchface {
                id: "12345".into()
            }
        );
    }

    #[test]
    fn classifies_quick_app_without_watchface_magic() {
        // 应用包没有表盘 magic / 表盘 ID，必须识别为快应用而不是报错。
        match classify(&fake_rpk()).unwrap() {
            InstallFile::QuickApp { info } => {
                assert_eq!(info.package, "com.example.app");
                assert_eq!(info.name, "Example");
            }
            other => panic!("expected quick app, got {other:?}"),
        }
    }

    #[test]
    fn rejects_unknown_file_with_clear_message() {
        let error = classify(b"not a watchface or an app").unwrap_err();
        let message = error.to_string();
        assert!(message.contains("无法识别的安装文件"), "{message}");
        assert!(message.contains("RPK"), "{message}");
    }

    #[test]
    fn watchface_with_invalid_id_still_reports_id_error() {
        let error = classify(&fake_watchface("12x")).unwrap_err();
        assert!(error.to_string().contains("表盘 id 应为数字"));
    }
}
