# App copy dữ liệu: bản thiết kế

Trạng thái: chờ anh duyệt cùng kế hoạch `docs/superpowers/plans/2026-12-23-fastcopy.md`.

## Mục đích

App Windows đơn giản, một người dùng (anh), chỉ làm một việc: chép dữ liệu từ ổ này sang ổ kia (USB, HDD, SSD), an toàn trước, rồi nhanh nhất có thể.

**Anh đã nói:** đơn giản; tập trung 100% vào copy; dữ liệu an toàn; cực nhanh; chạy Windows; anh tự dùng; cắm cổng nào thì app theo cổng đó; giao diện đẹp và dễ thao tác; Rust + Svelte + Tauri 2.
**Em đề xuất (anh sửa được):** mọi thứ còn lại trong tài liệu này.

## Không làm

- Không di chuyển (move), không đồng bộ, không xoá bất cứ gì ở nguồn.
- Không xoá file có sẵn ở đích, trừ khi anh chọn ghi đè đúng file đó.
- Không bộ cài, không tự cập nhật, không menu chuột phải, không chép qua ổ mạng (app từ chối và nói rõ).
- Bị coi là thất bại nếu app báo "xong" mà có file thiếu hoặc sai.

## Các hướng đã cân nhắc

| Hướng | Được | Mất |
|---|---|---|
| **Engine Rust nhỏ (chọn)** | Đọc nguồn một lần vừa chép vừa hash; điều khiển được cách chép theo cặp ổ | Tốn công viết và test nhất |
| Bọc `robocopy` | Nhanh có | Không verify nội dung, phải đọc nguồn hai lần |
| Fork FastCopy / Ultracopier | Sẵn tính năng | Code nặng, GPLv3 |

Chỉ học ý tưởng từ các repo trong `research/`, không chép code GPL sang.

## Màn hình

Một cửa sổ 880×620, co giãn được, tối thiểu 720×540. Theo chế độ sáng/tối của Windows.

    ┌───────────────────────┐      ┌───────────────────────┐
    │ TỪ                    │      │ ĐẾN                   │
    │ Kéo file, thư mục vào │  →   │ F:\Backup             │
    │ hoặc [Chọn]           │      │ HDD · còn 606 GB      │
    └───────────────────────┘      └───────────────────────┘
    [x] Kiểm tra lại từ đĩa sau khi chép        [ Bắt đầu ]

Bốn trạng thái trong cùng cửa sổ, không mở cửa sổ con:

1. **Chọn**: hai thẻ TỪ và ĐẾN. Kéo thả vào nửa trái là nguồn, nửa phải là đích. Có nút chọn cho người dùng bàn phím. Đủ nguồn và đích thì tự quét và hiện số file, dung lượng sẽ chép.
2. **Hỏi trùng** (chỉ khi có file trùng tên mà khác): ba lựa chọn, mỗi lựa chọn một dòng giải thích.
3. **Đang chép**: phần trăm lớn, thanh tiến độ, tốc độ, thời gian còn lại, tên file, nút Huỷ. Tiến độ hiện cả trên taskbar.
4. **Kết quả**: đã chép / bỏ qua / lỗi, danh sách lỗi có lý do, nút **Chạy lại** và **Chép tiếp**. Đích là USB thì nhắc Eject trước khi rút. Tắt kiểm tra thì ghi rõ "chưa kiểm tra".

Khi bật kiểm tra, thanh tiến độ tính cả phần đọc lại (tổng việc = 2 × dung lượng), để không đứng ở 100%. Đóng cửa sổ khi đang chép phải hỏi lại.

Phong cách: font Segoe UI Variable, một màu nhấn xanh ngọc, nền trung tính, bo góc 12 px, chuyển động dưới 200 ms và tắt theo `prefers-reduced-motion`. Tương phản chữ đạt WCAG AA, thao tác được hoàn toàn bằng bàn phím.

## Luồng chạy

1. **Quét nguồn**: đếm file, tổng dung lượng. Dừng trước khi ghi nếu: đích nằm trong nguồn, đích trùng nguồn, có thư mục nào sắp ghi lại nằm trong nguồn (ví dụ chép `T\Anh\Anh` vào `T` khi bên trong còn một `Anh`, hoặc thư mục đích là junction trỏ về nguồn), thiếu chỗ trống, ổ mạng, hoặc file từ 4 GB trở lên mà đích là FAT32.
   Thư mục nguồn `H:\Anh` thành `Đích\Anh`. Kéo cả ổ `H:\` thì nội dung vào thẳng thư mục đích, bỏ `System Volume Information` và `$RECYCLE.BIN`. File `*.fcpart` là file dở của app nên bỏ qua, có ghi trong báo cáo.
2. **So với đích**: cùng dung lượng và cùng giờ sửa (lệch tối đa 2 giây vì FAT/exFAT) thì bỏ qua. Trùng tên mà khác thì hỏi **một lần** cho cả đợt: ghi đè / giữ cả hai / bỏ qua. Mặc định: giữ cả hai (thêm ` (2)`, ` (3)`…). Nếu bản đánh số đã có và giống nguồn thì bỏ qua, nên chạy lại không đẻ thêm bản.
   Hai nguồn trong cùng đợt trùng tên nhau thì luôn giữ cả hai, không bao giờ đè lên nhau.
3. **Nhận diện ổ**: ổ vật lý (`IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS`) và HDD/SSD (`StorageDeviceSeekPenaltyProperty`). Không hỏi được thì coi như HDD (ổ USB của anh trả lỗi cho câu hỏi này).
4. **Chép** theo bảng dưới.
5. **Báo cáo**.

### Chọn cách chép

| Trường hợp | Cách chép |
|---|---|
| File từ 16 MB, hai ổ khác nhau, hoặc SSD | Đọc và ghi song song, khối 4 MB, 8 vùng đệm, từng file một |
| File từ 16 MB, cùng một HDD | Đọc đầy khối 256 MB rồi mới ghi, luân phiên |
| File 1–16 MB | Đọc cả file vào RAM; 4 file cùng lúc, cùng một HDD thì 1 |
| File dưới 1 MB | Đọc cả file vào RAM; 32 file cùng lúc trên mọi loại ổ |

File lớn dùng `FILE_FLAG_NO_BUFFERING` (vùng đệm căn theo sector, cắt phần đuôi thừa về đúng dung lượng) và giữ chỗ trước bằng `FileAllocationInfo`, không dùng `SetEndOfFile`, để file dở không trông như đủ.

### Số đo đã dùng để chốt (2026-12-23, máy của anh, tắt kiểm tra, tính cả thời gian ép xuống đĩa)

| Phép đo (trung vị) | fcp | robocopy | Cách của Explorer |
|---|---|---|---|
| File lớn NVMe → HDD | 148 MB/s | 150 | 143 |
| File lớn NVMe → USB 2.0 | 41 MB/s | 41 | 40 |
| File lớn NVMe → NVMe | 1151 MB/s | 1027 | 942 |
| 2,5 GB trong cùng một HDD | 82 MB/s | chưa đo | 51 |
| 512 MB trong cùng một HDD | 83 MB/s | chưa đo | 85 |
| 16 KB, NVMe → HDD | 174 file/s | 129 | 61 |
| 16 KB, HDD → NVMe | 1491 file/s | 616 | 435 |
| 16 KB, NVMe → USB 2.0 | 263 file/s | 330 | 225 |
| 4 MB, NVMe → HDD | 38 MB/s | 41 | 39 |

Chênh dưới khoảng 15% là nhiễu. Hai dòng 2,5 GB và 512 MB đo trước khi chỉnh file nhỏ, phần chép file lớn cùng HDD không đổi. Chỉ tiêu 1,5 lần trong cùng HDD chỉ đạt với file lớn hơn RAM trống mà Windows dùng làm bộ đệm; file vừa thì Windows cũng tự gom và đã sát trần của ổ. Chép ảnh 4 MB lên HDD bị giới hạn bởi chính ổ: ghi cả loạt rồi mới ép xuống đĩa cũng không nhanh hơn.

### Chuỗi an toàn cho từng file

1. Ghi vào `<tên>.fcpart` trong cùng thư mục đích (tên quá dài thì dùng tên ngắn sinh từ hash); tính XXH3-128 ngay lúc đọc nguồn.
2. Xem lại dung lượng và giờ sửa của nguồn; nếu nguồn đổi giữa chừng thì báo lỗi file đó.
3. Đặt lại giờ của file, rồi `FlushFileBuffers`.
4. Mở lại bằng `NO_BUFFERING`, đọc từ đĩa, so hash. Sai thì xoá file tạm, chép lại một lần; vẫn sai thì báo lỗi.
5. Đặt lại thuộc tính, rồi đổi tên sang tên thật bằng `MoveFileExW`. File cũ ở đích còn nguyên tới đúng bước này. File cũ là read-only thì gỡ cờ ngay trước khi đổi tên, vì Windows từ chối đè (đã thử).

Tắt kiểm tra chỉ bỏ bước 4.

### Khi có sự cố

- Giữ máy không tự ngủ trong lúc chép.
- Lỗi một file: ghi nhận, chép tiếp file khác.
- Ổ biến mất hoặc hết chỗ: dừng cả đợt, báo rõ.
- Bấm Huỷ: xoá file tạm đang dở.
- Mất điện hoặc app bị tắt: chỉ còn sót `.fcpart`. Chạy lại sẽ bỏ qua file đã xong và chép lại file dở từ đầu. Chỉ dọn `.fcpart` ứng với file trong đợt chép.

## Giới hạn đã biết

- Không chép quyền NTFS (ACL) và alternate data stream.
- Symlink và junction nằm trong nguồn: bỏ qua, có ghi trong báo cáo. Chọn thẳng một link làm nguồn thì báo lỗi.
- Không chép tiếp từ giữa file.
- Trên NTFS, mất điện giữa đợt có thể khiến vài file vừa xong quay lại thành `.fcpart`; chạy lại sẽ chép tiếp. App chỉ báo xong sau lần ép xuống đĩa cuối đợt.
- Đọc lại từ đĩa bỏ qua cache của Windows, nhưng không bỏ qua được bộ đệm nằm trong chính ổ đĩa.
- Verify phát hiện ghi sai, không phát hiện được việc nguồn tự đọc ra dữ liệu sai ngay từ đầu.

- Thư mục giữ ngày sửa của nguồn; ngày tạo chỉ đặt cho thư mục app vừa tạo. Thuộc tính ẩn/chỉ đọc của thư mục không được chép.

## Công nghệ

- **Engine**: crate Rust riêng, không biết gì về giao diện, chạy và test độc lập. `windows`, `xxhash-rust`.
- **App**: Tauri 2 (ghim bản 2.x; bản 3 còn alpha), Svelte 5 + TypeScript + Vite, không SvelteKit.
- Tiến độ gửi qua `Channel` của Tauri, tối đa 10 lần mỗi giây.
- Kết quả: một file `fastcopy.exe`, dùng WebView2 có sẵn trong Windows 11.

## Thế nào là đạt

- Test tự động: file rỗng, file lẻ sector, tên tiếng Việt, đường dẫn dài hơn 260 ký tự, trùng tên, nguồn đổi giữa chừng, đích nằm trong nguồn.
- Cố ý làm hỏng một byte trước bước đọc lại: app phải phát hiện.
- Giết app giữa chừng: không có file dở nào mang tên thật; chạy lại thì đủ.
- Rút USB khi đang chép: báo lỗi, không treo, không báo "xong".
- Tốc độ khi tắt kiểm tra: file lớn không thua `robocopy /J` quá 5% (trung vị nhiều lượt); chép file rất lớn trong cùng một HDD nhanh hơn Explorer ít nhất 1,5 lần.

## Thứ tự làm

1. Engine kèm test, chạy bằng dòng lệnh.
2. Đo và chốt các con số tạm (1 MB, 4 luồng, 32 luồng).
3. Giao diện.
4. Test thật với USB 2.0, USB 3.0 và rút dây.

## Để người làm tự quyết

Cách chia module, chi tiết giao diện, câu chữ thông báo, cách tính thời gian còn lại.
