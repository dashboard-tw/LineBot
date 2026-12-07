use axum::http::header;
use axum::response::IntoResponse;

const INDEX: &str = include_str!("../web/index.html");
const AVATAR: &[u8] = include_bytes!("../web/avatar.png");
const WELCOME: &[u8] = include_bytes!("../web/welcome.png");
const CSP: &str = "default-src 'none'; img-src 'self' https://qr-official.line.me https://scdn.line-apps.com; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

pub async fn index() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=300"),
            (header::CONTENT_SECURITY_POLICY, CSP),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::REFERRER_POLICY, "strict-origin-when-cross-origin"),
        ],
        INDEX,
    )
}

pub async fn avatar() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "image/png"),
            (header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        AVATAR,
    )
}

pub async fn welcome() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "image/png"),
            (header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        WELCOME,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_links_only_to_expected_sites() {
        for link in INDEX.split("href=\"").skip(1) {
            let url = link.split('"').next().unwrap();
            assert!(
                url == "avatar.png"
                    || url.starts_with("https://dashboard.tw")
                    || url.starts_with("https://line.me/R/ti/p/@001pffsf")
                    || url == "https://lin.ee/uJsbMqD",
                "{url}"
            );
        }
    }
}
