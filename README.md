# API rút gọn link

**Mục tiêu:** gửi link dài, nhận link ngắn; mở link ngắn thì chuyển về link gốc.

**Học được:** async, web, database, test HTTP.

**Folder code:** `~/source-code/rut-gon-link`

**Thư viện:** `axum`, `tokio`, `sqlx` với SQLite, `serde`, `url`, `rand`.

## API

| Yêu cầu | Kết quả |
|---|---|
| `POST /links` với `{"url": "https://..."}` | `201` và `{"code": "aB3xY9k"}` |
| `GET /{code}` | `307` chuyển về link gốc |
| Mã không tồn tại | `404` |
| URL không hợp lệ | `400` |

## Các bước

1. Dựng server `axum` với một đường dẫn kiểm tra còn sống.
2. Tạo bảng `links(code PRIMARY KEY, url, created_at)`.
3. Làm `POST /links`: chỉ nhận `http` và `https`, tạo mã ngẫu nhiên 7 ký tự, trùng thì thử lại.
4. Làm `GET /{code}`.
5. Viết test gọi qua HTTP với database tạm.

## Kiểm tra

- `javascript:` và chuỗi không phải URL bị từ chối.
- Khởi động lại server, link cũ vẫn dùng được.
- Truy vấn SQL dùng tham số, không ghép chuỗi.

**Chưa làm:** đăng nhập, thống kê lượt bấm. Chỉ chạy trên `127.0.0.1`; trước khi đưa lên mạng phải thêm đăng nhập và giới hạn tần suất, nếu không sẽ bị lợi dụng để phát tán link lừa đảo.
