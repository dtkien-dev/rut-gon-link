# Rút gọn link

Trang web nhỏ chạy trên máy của bạn: dán link dài, nhận link ngắn. Mở link ngắn thì chuyển về link gốc. Có thể tự đặt tên cho link ngắn. Trang hiện mọi link đã tạo, số lượt bấm, nút chép và nút xóa.

Đây là dự án học Rust: async, web với `axum`, database SQLite và test HTTP.

## Dùng thử

Đã thử với Rust 1.101 trên macOS.

```sh
cargo run
```

Mở http://127.0.0.1:3000 trên trình duyệt. Nhấn Ctrl+C trong Terminal để dừng.

Link được lưu trong file `links.db` ở folder đang chạy lệnh, nên khởi động lại vẫn còn. File từ bản cũ được tự nâng cấp khi chạy bản mới: link cũ giữ nguyên, lượt bấm tính từ 0.

## API

| Yêu cầu | Kết quả |
|---|---|
| `POST /links` với `{"url": "https://..."}` | `201` và `{"code": "aB3xY9k"}` |
| `POST /links` với `{"url": "https://...", "code": "tai-lieu"}` | `201`, hoặc `409` nếu tên đã có link khác dùng |
| `DELETE /links/{code}` | `204`, hoặc `404` nếu không có |
| `GET /links` | `200` và danh sách `{"code", "url", "clicks"}`, mới nhất trước |
| `GET /{code}` | `307` chuyển về link gốc, cộng 1 lượt bấm |
| Mã không tồn tại | `404` |
| Link hoặc tên không hợp lệ | `400` |

Chỉ nhận link `http` và `https`, dài tối đa 2048 ký tự. Tên tự đặt gồm chữ không dấu, số, dấu `-` và `_`, tối đa 50 ký tự, phân biệt hoa thường, và không được là `links`.

Xóa link là xóa hẳn, mất cả số lượt bấm. Tên đã xóa dùng lại được cho link khác.

## Giới hạn

Server chỉ nhận kết nối từ chính máy này, nên link ngắn chưa gửi cho người khác dùng được. Trước khi đưa lên mạng phải thêm đăng nhập và giới hạn tần suất, nếu không sẽ bị lợi dụng để phát tán link lừa đảo.

## Test

`cargo test`
