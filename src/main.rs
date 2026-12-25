mod app;

use std::error::Error;

use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let app = app::router(app::open("links.db").await?);
    // Chỉ máy này truy cập được. Chưa có đăng nhập nên đừng đổi thành 0.0.0.0.
    let listener = TcpListener::bind("127.0.0.1:3000").await?;
    println!("Mở http://127.0.0.1:3000 trên trình duyệt. Nhấn Ctrl+C để dừng.");
    axum::serve(listener, app).await?;
    Ok(())
}
