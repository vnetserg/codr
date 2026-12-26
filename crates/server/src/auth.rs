use axum::{
    extract::Query,
    http::{HeaderMap, StatusCode, Uri, header},
    response::{IntoResponse, Redirect, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use constant_time_eq::constant_time_eq;
use rand::distr::{Alphanumeric, SampleString};
use serde::Deserialize;

pub struct Auth {
    token: String,
    cookie: String,
    pub scope: String,
}

fn secret() -> String {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).expect("OS randomness unavailable");
    URL_SAFE_NO_PAD.encode(bytes)
}

#[derive(Deserialize)]
struct Login {
    token: String,
}

impl Auth {
    pub fn new(port: u16) -> Self {
        Self {
            token: secret(),
            cookie: format!("codr_{port}={}", secret()),
            // Cookies are shared across ports. Keep this one off other local
            // apps' usual paths. Knowing this path alone grants no access.
            scope: format!("/{}", Alphanumeric.sample_string(&mut rand::rng(), 12)),
        }
    }

    pub fn launch_url(&self, host: &str) -> String {
        format!("http://{host}/?token={}", self.token)
    }

    pub fn denied() -> Response {
        (
            StatusCode::UNAUTHORIZED,
            "Codr requires authentication. Open the full URL printed by the running server.",
        )
            .into_response()
    }

    pub fn login(&self, uri: &Uri) -> Response {
        let Ok(Query(login)) = Query::<Login>::try_from_uri(uri) else {
            return Self::denied();
        };
        if !constant_time_eq(self.token.as_bytes(), login.token.as_bytes()) {
            return Self::denied();
        }
        let path = format!("{}/", self.scope);
        let mut response = Redirect::to(&path).into_response();
        let cookie = format!("{}; Path={path}; HttpOnly; SameSite=Strict", self.cookie);
        response
            .headers_mut()
            .insert(header::SET_COOKIE, cookie.parse().unwrap());
        response
    }

    pub fn authorized(&self, headers: &HeaderMap) -> bool {
        headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|header| header.to_str().ok())
            .flat_map(|cookies| cookies.split(';'))
            .any(|cookie| constant_time_eq(self.cookie.as_bytes(), cookie.trim().as_bytes()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_single_valid_token_can_issue_a_session() {
        let auth = Auth::new(4317);
        for path in [
            "/".to_string(),
            "/?token=".to_string(),
            format!("/?token={}x", auth.token),
            format!("/?token={}&token=other", auth.token),
        ] {
            let response = auth.login(&path.parse().unwrap());
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
            assert!(!response.headers().contains_key(header::SET_COOKIE));
        }

        let response = auth.login(&auth.launch_url("127.0.0.1:4317").parse().unwrap());
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        let headers = response.headers();
        assert_eq!(headers[header::LOCATION], format!("{}/", auth.scope));
        assert!(
            headers[header::SET_COOKIE]
                .as_bytes()
                .starts_with(auth.cookie.as_bytes())
        );
        assert!(
            !headers[header::SET_COOKIE]
                .to_str()
                .unwrap()
                .contains(&auth.token)
        );
    }

    #[test]
    fn only_an_exact_current_session_cookie_is_authorized() {
        let auth = Auth::new(4317);
        let mut headers = HeaderMap::new();
        assert!(!auth.authorized(&headers));
        for forged in [
            format!("other={}", auth.cookie),
            format!("{}x", auth.cookie),
            format!("codr_4317={}", auth.token),
        ] {
            headers.insert(header::COOKIE, forged.parse().unwrap());
            assert!(!auth.authorized(&headers));
        }
        let cookie = format!("other=x; {}; theme=nord", auth.cookie);
        headers.insert(header::COOKIE, cookie.parse().unwrap());
        assert!(auth.authorized(&headers));
        assert!(!Auth::new(4317).authorized(&headers));
    }
}
