use std::path::Path as FilePath;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{Html, Redirect};
use axum::routing::{get, post};
use axum::{Json, Router};
use rand::distr::{Alphanumeric, SampleString};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use sqlx::sqlite::SqliteConnectOptions;
use url::Url;

const MAX_URL_LENGTH: usize = 2048;

type Failure = (StatusCode, &'static str);

#[derive(Deserialize)]
struct NewLink {
    url: String,
}

#[derive(Serialize, Deserialize)]
struct Created {
    code: String,
}

pub async fn open(path: impl AsRef<FilePath>) -> Result<SqlitePool, sqlx::Error> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true);
    let db = SqlitePool::connect_with(options).await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS links (
            code TEXT PRIMARY KEY,
            url TEXT NOT NULL,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        )",
    )
    .execute(&db)
    .await?;
    Ok(db)
}

pub fn router(db: SqlitePool) -> Router {
    Router::new()
        .route("/", get(Html(include_str!("index.html"))))
        .route("/links", post(create))
        .route("/{code}", get(follow))
        .with_state(db)
}

async fn create(
    State(db): State<SqlitePool>,
    Json(link): Json<NewLink>,
) -> Result<(StatusCode, Json<Created>), Failure> {
    let url = parse(&link.url).ok_or((
        StatusCode::BAD_REQUEST,
        "Link phải bắt đầu bằng http:// hoặc https:// và không quá 2048 ký tự",
    ))?;
    let code = save(&db, &url, random_code).await.map_err(database_error)?;
    Ok((StatusCode::CREATED, Json(Created { code })))
}

async fn follow(
    State(db): State<SqlitePool>,
    Path(code): Path<String>,
) -> Result<Redirect, Failure> {
    let url: Option<String> = sqlx::query_scalar("SELECT url FROM links WHERE code = ?")
        .bind(code)
        .fetch_optional(&db)
        .await
        .map_err(database_error)?;
    let url = url.ok_or((StatusCode::NOT_FOUND, "Không có link này"))?;
    Ok(Redirect::temporary(&url))
}

/// Chỉ nhận http và https, để link rút gọn không chạy được `javascript:` hay mở file trên máy.
fn parse(text: &str) -> Option<Url> {
    let url = Url::parse(text).ok()?;
    let allowed = matches!(url.scheme(), "http" | "https") && url.as_str().len() <= MAX_URL_LENGTH;
    allowed.then_some(url)
}

fn random_code() -> String {
    Alphanumeric.sample_string(&mut rand::rng(), 7)
}

/// Lưu link và trả về mã. Mã đã có người dùng thì xin mã khác.
async fn save(
    db: &SqlitePool,
    url: &Url,
    mut new_code: impl FnMut() -> String,
) -> Result<String, sqlx::Error> {
    loop {
        let code = new_code();
        let saved = sqlx::query(
            "INSERT INTO links (code, url) VALUES (?, ?) ON CONFLICT (code) DO NOTHING",
        )
        .bind(&code)
        .bind(url.as_str())
        .execute(db)
        .await?;
        if saved.rows_affected() == 1 {
            return Ok(code);
        }
    }
}

fn database_error(error: sqlx::Error) -> Failure {
    eprintln!("lỗi database: {error}");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        "Máy chủ gặp lỗi, hãy thử lại",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, Response, header};
    use std::path::PathBuf;
    use tower::ServiceExt;

    /// File database riêng cho mỗi test, tự xóa khi test kết thúc.
    struct TempDb(PathBuf);

    impl TempDb {
        fn new(test: &str) -> Self {
            let name = format!("rut-gon-link-{test}-{}.db", std::process::id());
            Self(std::env::temp_dir().join(name))
        }

        async fn open(&self) -> SqlitePool {
            open(&self.0).await.unwrap()
        }
    }

    impl Drop for TempDb {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    async fn shorten(db: &SqlitePool, url: &str) -> Response<Body> {
        let request = Request::post("/links")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(format!("{{\"url\": {url:?}}}")))
            .unwrap();
        router(db.clone()).oneshot(request).await.unwrap()
    }

    async fn visit(db: &SqlitePool, path: &str) -> Response<Body> {
        let request = Request::get(path).body(Body::empty()).unwrap();
        router(db.clone()).oneshot(request).await.unwrap()
    }

    #[tokio::test]
    async fn links_still_work_after_a_restart() {
        let file = TempDb::new("restart");
        let url = "https://example.com/tim?q=a%20b&trang=2#cuoi";

        let db = file.open().await;
        let response = shorten(&db, url).await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let body = to_bytes(response.into_body(), 1000).await.unwrap();
        let Json(Created { code }) = Json::from_bytes(&body).unwrap();
        assert_eq!(code.len(), 7);
        db.close().await;

        let response = visit(&file.open().await, &format!("/{code}")).await;
        assert_eq!(response.status(), StatusCode::TEMPORARY_REDIRECT);
        assert_eq!(response.headers()[header::LOCATION], url);
    }

    #[tokio::test]
    async fn unsafe_or_invalid_links_are_rejected() {
        let file = TempDb::new("invalid");
        let db = file.open().await;
        let too_long = format!("https://example.com/{}", "a".repeat(MAX_URL_LENGTH));
        for url in [
            "",
            "khong phai link",
            "example.com",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "https://",
            &too_long,
        ] {
            let status = shorten(&db, url).await.status();
            assert_eq!(status, StatusCode::BAD_REQUEST, "{url:?}");
        }
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM links")
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!(count, 0);
    }

    #[tokio::test]
    async fn unknown_codes_are_not_found() {
        let file = TempDb::new("unknown");
        let db = file.open().await;
        shorten(&db, "https://example.com").await;
        for path in ["/khongco", "/'%20OR%20'1'='1"] {
            assert_eq!(visit(&db, path).await.status(), StatusCode::NOT_FOUND);
        }
    }

    #[tokio::test]
    async fn a_taken_code_is_never_overwritten() {
        let file = TempDb::new("taken");
        let db = file.open().await;
        let first = Url::parse("https://example.com/1").unwrap();
        let second = Url::parse("https://example.com/2").unwrap();
        save(&db, &first, || "trung".to_string()).await.unwrap();

        let mut codes = ["trung", "moi"].into_iter();
        let code = save(&db, &second, || codes.next().unwrap().to_string())
            .await
            .unwrap();
        assert_eq!(code, "moi");
        for (path, url) in [("/trung", &first), ("/moi", &second)] {
            let response = visit(&db, path).await;
            assert_eq!(response.headers()[header::LOCATION], url.as_str());
        }
    }
}
