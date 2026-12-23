pub mod copy_file;
pub mod job;
pub mod plan;
pub mod scan;
pub mod types;
pub mod win;

/// Đường dẫn để hiện cho người dùng, bỏ tiền tố `\\?\` mà engine dùng bên trong.
pub fn show(p: &std::path::Path) -> String {
    let text = p.display().to_string();
    match text.strip_prefix(r"\\?\") {
        Some(rest) => rest
            .strip_prefix(r"UNC\")
            .map_or(rest.into(), |r| format!(r"\\{r}")),
        None => text,
    }
}

/// Câu báo lỗi cho người dùng.
pub fn message(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(2 | 3) => "Không tìm thấy file hoặc thư mục.".into(),
        Some(5) => "Không có quyền truy cập.".into(),
        Some(19) => "Ổ đích đang bị khoá ghi.".into(),
        Some(23 | 1117) => "Ổ đĩa bị lỗi khi đọc hoặc ghi, có thể đang hỏng.".into(),
        Some(32 | 33) => "File đang được chương trình khác dùng.".into(),
        Some(39 | 112) => "Ổ đích đã hết chỗ trống.".into(),
        Some(21 | 55 | 433 | 1006 | 1167) => "Ổ đĩa đã bị ngắt kết nối.".into(),
        Some(80 | 183) => "Ở đích vừa có file trùng tên. Hãy chạy lại.".into(),
        Some(206) => "Tên hoặc đường dẫn quá dài.".into(),
        _ => format!("Lỗi hệ thống: {e}"),
    }
}
