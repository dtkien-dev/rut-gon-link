use std::path::Path as FilePath;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{Html, Redirect};
use axum::routing::{delete, get};
use axum::{Json, Router};
use rand::distr::{Alphanumeric, SampleString};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use sqlx::sqlite::SqliteConnectOptions;
use url::Url;

const MAX_URL_LENGTH: usize = 2048;
const MAX_CODE_LENGTH: usize = 50;

type Failure = (StatusCode, &'static str);

#[derive(Deserialize)]
struct NewLink {
    url: String,
    /// Tên tự đặt. Không có thì dùng mã ngẫu nhiên.
    code: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Created {
    code: String,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Link {
    code: String,
    url: String,
    clicks: i64,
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
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            clicks INTEGER NOT NULL DEFAULT 0
        )",
    )
    .execute(&db)
    .await?;
    // File tạo từ bản cũ chưa có cột đếm lượt bấm.
    let has_clicks: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('links') WHERE name = 'clicks')",
    )
    .fetch_one(&db)
    .await?;
    if !has_clicks {
        sqlx::query("ALTER TABLE links ADD COLUMN clicks INTEGER NOT NULL DEFAULT 0")
            .execute(&db)
            .await?;
    }
    Ok(db)
}

pub fn router(db: SqlitePool) -> Router {
    Router::new()
        .route("/", get(Html(include_str!("index.html"))))
        .route("/links", get(list).post(create))
        .route("/links/{code}", delete(remove))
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
    let code = match link.code {
        Some(code) => {
            if !valid_code(&code) {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "Tên link chỉ gồm chữ không dấu, số, dấu - và _, tối đa 50 ký tự, và không được là \"links\"",
                ));
            }
            if !insert(&db, &code, &url).await.map_err(database_error)? {
                return Err((
                    StatusCode::CONFLICT,
                    "Tên này đã có link khác dùng, hãy chọn tên khác",
                ));
            }
            code
        }
        None => save(&db, &url, random_code).await.map_err(database_error)?,
    };
    Ok((StatusCode::CREATED, Json(Created { code })))
}

/// Mọi link đã tạo, mới nhất lên đầu.
// shortcut: trả về tất cả một lần, thêm phân trang khi có hàng nghìn link.
async fn list(State(db): State<SqlitePool>) -> Result<Json<Vec<Link>>, Failure> {
    let rows: Vec<(String, String, i64)> =
        sqlx::query_as("SELECT code, url, clicks FROM links ORDER BY rowid DESC")
            .fetch_all(&db)
            .await
            .map_err(database_error)?;
    let links = rows
        .into_iter()
        .map(|(code, url, clicks)| Link { code, url, clicks })
        .collect();
    Ok(Json(links))
}

async fn remove(
    State(db): State<SqlitePool>,
    Path(code): Path<String>,
) -> Result<StatusCode, Failure> {
    let removed = sqlx::query("DELETE FROM links WHERE code = ?")
        .bind(code)
        .execute(&db)
        .await
        .map_err(database_error)?;
    if removed.rows_affected() == 0 {
        return Err((StatusCode::NOT_FOUND, "Không có link này"));
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn follow(
    State(db): State<SqlitePool>,
    Path(code): Path<String>,
) -> Result<Redirect, Failure> {
    let url: Option<String> =
        sqlx::query_scalar("UPDATE links SET clicks = clicks + 1 WHERE code = ? RETURNING url")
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

/// `links` là đường dẫn của API nên link mang tên đó sẽ không mở được.
fn valid_code(code: &str) -> bool {
    (1..=MAX_CODE_LENGTH).contains(&code.len())
        && code != "links"
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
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
        if insert(db, &code, url).await? {
            return Ok(code);
        }
    }
}

/// Trả về `false` nếu mã đã có link khác dùng. Link cũ giữ nguyên.
async fn insert(db: &SqlitePool, code: &str, url: &Url) -> Result<bool, sqlx::Error> {
    let saved =
        sqlx::query("INSERT INTO links (code, url) VALUES (?, ?) ON CONFLICT (code) DO NOTHING")
            .bind(code)
            .bind(url.as_str())
            .execute(db)
            .await?;
    Ok(saved.rows_affected() == 1)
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

    async fn post(db: &SqlitePool, body: String) -> Response<Body> {
        let request = Request::post("/links")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body))
            .unwrap();
        router(db.clone()).oneshot(request).await.unwrap()
    }

    async fn shorten(db: &SqlitePool, url: &str) -> Response<Body> {
        post(db, format!("{{\"url\": {url:?}}}")).await
    }

    async fn shorten_as(db: &SqlitePool, url: &str, code: &str) -> StatusCode {
        let body = format!("{{\"url\": {url:?}, \"code\": {code:?}}}");
        post(db, body).await.status()
    }

    async fn delete_link(db: &SqlitePool, code: &str) -> StatusCode {
        let request = Request::delete(format!("/links/{code}"))
            .body(Body::empty())
            .unwrap();
        router(db.clone()).oneshot(request).await.unwrap().status()
    }

    async fn visit(db: &SqlitePool, path: &str) -> Response<Body> {
        let request = Request::get(path).body(Body::empty()).unwrap();
        router(db.clone()).oneshot(request).await.unwrap()
    }

    async fn all_links(db: &SqlitePool) -> Vec<Link> {
        let response = visit(db, "/links").await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), 10_000).await.unwrap();
        Json::from_bytes(&body).unwrap().0
    }

    fn link(code: &str, url: &str, clicks: i64) -> Link {
        Link {
            code: code.into(),
            url: url.into(),
            clicks,
        }
    }

    #[tokio::test]
    async fn the_list_is_newest_first_and_counts_clicks() {
        let file = TempDb::new("list");
        let db = file.open().await;
        assert!(all_links(&db).await.is_empty());

        for n in ["1", "2"] {
            let url = Url::parse(&format!("https://example.com/{n}")).unwrap();
            save(&db, &url, || format!("ma{n}")).await.unwrap();
        }
        for path in ["/ma1", "/ma1", "/khongco"] {
            visit(&db, path).await;
        }
        assert_eq!(
            all_links(&db).await,
            [
                link("ma2", "https://example.com/2", 0),
                link("ma1", "https://example.com/1", 2),
            ]
        );
    }

    #[tokio::test]
    async fn files_from_the_old_version_keep_their_links() {
        let file = TempDb::new("old");
        let options = SqliteConnectOptions::new()
            .filename(&file.0)
            .create_if_missing(true);
        let old = SqlitePool::connect_with(options).await.unwrap();
        for statement in [
            "CREATE TABLE links (
                code TEXT PRIMARY KEY,
                url TEXT NOT NULL,
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            )",
            "INSERT INTO links (code, url) VALUES ('cu', 'https://example.com/cu')",
        ] {
            sqlx::query(statement).execute(&old).await.unwrap();
        }
        old.close().await;

        let db = file.open().await;
        visit(&db, "/cu").await;
        db.close().await;
        // Mở lại lần nữa: không nâng cấp hai lần, không mất số đếm.
        let expected = [link("cu", "https://example.com/cu", 1)];
        assert_eq!(all_links(&file.open().await).await, expected);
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
    async fn custom_names_work_and_never_replace_another_link() {
        let file = TempDb::new("custom");
        let db = file.open().await;
        let first = "https://example.com/1";
        let longest = "a".repeat(MAX_CODE_LENGTH);
        for code in ["Tai-lieu_2026", &longest] {
            let status = shorten_as(&db, first, code).await;
            assert_eq!(status, StatusCode::CREATED, "{code:?}");
        }
        let status = shorten_as(&db, "https://example.com/2", "Tai-lieu_2026").await;
        assert_eq!(status, StatusCode::CONFLICT);
        let response = visit(&db, "/Tai-lieu_2026").await;
        assert_eq!(response.headers()[header::LOCATION], first);

        let too_long = "a".repeat(MAX_CODE_LENGTH + 1);
        for code in ["", "links", "a/b", "có dấu", "a b", "a?b", "..", &too_long] {
            let status = shorten_as(&db, first, code).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{code:?}");
        }
        assert_eq!(all_links(&db).await.len(), 2);
    }

    #[tokio::test]
    async fn deleting_removes_only_that_link_and_frees_its_name() {
        let file = TempDb::new("delete");
        let db = file.open().await;
        for code in ["giu", "xoa"] {
            shorten_as(&db, "https://example.com/cu", code).await;
        }
        assert_eq!(delete_link(&db, "xoa").await, StatusCode::NO_CONTENT);
        assert_eq!(visit(&db, "/xoa").await.status(), StatusCode::NOT_FOUND);
        assert_eq!(delete_link(&db, "xoa").await, StatusCode::NOT_FOUND);
        assert_eq!(
            all_links(&db).await,
            [link("giu", "https://example.com/cu", 0)]
        );

        let status = shorten_as(&db, "https://example.com/moi", "xoa").await;
        assert_eq!(status, StatusCode::CREATED);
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
