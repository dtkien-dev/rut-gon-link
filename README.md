# Rút gọn link

Trang web nhỏ chạy trên máy của bạn: dán link dài, nhận link ngắn. Mở link ngắn thì chuyển về link gốc.

Đây là dự án học Rust: async, web với `axum`, database SQLite và test HTTP.

## Dùng thử

Đã thử với Rust 1.101 trên macOS.

```sh
cargo run
```

Mở http://127.0.0.1:3000 trên trình duyệt. Nhấn Ctrl+C trong Terminal để dừng.

Link được lưu trong file `links.db` ở folder đang chạy lệnh, nên khởi động lại vẫn còn.

## API

| Yêu cầu | Kết quả |
|---|---|
| `POST /links` với `{"url": "https://..."}` | `201` và `{"code": "aB3xY9k"}` |
| `GET /{code}` | `307` chuyển về link gốc |
| Mã không tồn tại | `404` |
| Link không hợp lệ | `400` |

Chỉ nhận link `http` và `https`, dài tối đa 2048 ký tự.

## Giới hạn

Server chỉ nhận kết nối từ chính máy này, nên link ngắn chưa gửi cho người khác dùng được. Trước khi đưa lên mạng phải thêm đăng nhập và giới hạn tần suất, nếu không sẽ bị lợi dụng để phát tán link lừa đảo.

## Test

`cargo test`
