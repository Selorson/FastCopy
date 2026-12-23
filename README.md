# FastCopy

App Windows chép dữ liệu từ ổ này sang ổ kia. Mỗi file chỉ hiện tên thật ở đích sau khi đã được đọc lại từ đĩa và khớp với nguồn (khi bật kiểm tra, là mặc định).

## Cách dùng

1. Mở `fastcopy.exe`, không cần cài đặt. Cần Windows 11, hoặc Windows 10 có WebView2.
2. Kéo file, thư mục hoặc cả ổ đĩa vào ô **Từ**. Kéo thư mục đích vào ô **Đến**.
3. Bấm **Bắt đầu**.

- Bị huỷ, mất điện hay rút ổ giữa chừng thì chạy lại: file đã chép xong được bỏ qua.
- File trùng tên mà khác nhau thì app hỏi một lần cho cả đợt.
- Tắt "Kiểm tra lại từ đĩa" thì nhanh hơn, nhưng không phát hiện được lỗi ghi của ổ đích.
- App không bao giờ ghi, đổi tên hay xoá ở nguồn.
- Đích là USB thì bấm Eject trước khi rút.

## Giới hạn

- Không chép quyền NTFS (ACL), alternate data stream, symlink và junction.
- Chưa hỗ trợ ổ mạng.
- File dở được chép lại từ đầu, không chép tiếp từ giữa.
- File có sẵn ở đích được nhận ra bằng dung lượng và giờ sửa, không so nội dung.
- Kiểm tra bỏ qua được cache của Windows, không bỏ qua được bộ đệm bên trong ổ đĩa.

Lý do thiết kế và số đo tốc độ: [bản thiết kế](docs/superpowers/specs/2026-12-23-fastcopy-design.md).

## Build

Cần Rust 1.94 trở lên (MSVC) và Node 22.13 trở lên.

    npm install
    npx tauri build        # ra target/release/fastcopy.exe

Kiểm tra: `cargo test`, `npm test`, `npm run check`. Đo tốc độ: `cargo build --release -p engine` rồi `python bench/bench.py big D:\ F:\`.

`npm run dev` mở giao diện với dữ liệu giả trong trình duyệt, ví dụ `http://localhost:5173/?view=running`.
