use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use chrono::{DateTime, Utc};
use jsonwebtoken::{decode, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation};
use rand::{distributions::Alphanumeric, Rng};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;
use uuid::Uuid;
use vortabase_core::config::AuthConfig;

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("password hashing failed")]
    PasswordHash,
    #[error("invalid credentials")]
    InvalidCredentials,
    #[error("token generation failed")]
    TokenGeneration,
    #[error("token verification failed")]
    TokenVerification,
}

#[derive(Clone)]
pub struct AuthService {
    issuer: String,
    audience: String,
    encoding_key: EncodingKey,
    decoding_key: DecodingKey,
    access_ttl_seconds: i64,
    refresh_ttl_seconds: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthClaims {
    pub iss: String,
    pub aud: String,
    pub sub: String,
    pub exp: usize,
    pub nbf: usize,
    pub iat: usize,
    pub jti: String,
    pub project_id: String,
    pub role: String,
    pub session_id: String,
}

#[derive(Debug, Clone)]
pub struct RefreshTokenMaterial {
    pub token: String,
    pub token_hash: String,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TokenPair {
    pub access_token: String,
    pub refresh_token: String,
    pub token_type: String,
    pub expires_in: i64,
}

impl AuthService {
    pub fn new(config: &AuthConfig) -> Self {
        Self {
            issuer: config.issuer.clone(),
            audience: config.audience.clone(),
            encoding_key: EncodingKey::from_secret(config.jwt_secret.as_bytes()),
            decoding_key: DecodingKey::from_secret(config.jwt_secret.as_bytes()),
            access_ttl_seconds: config.access_ttl_seconds,
            refresh_ttl_seconds: config.refresh_ttl_seconds,
        }
    }

    pub fn hash_password(&self, password: &str) -> Result<String, AuthError> {
        let salt = SaltString::generate(&mut OsRng);
        Argon2::default()
            .hash_password(password.as_bytes(), &salt)
            .map(|hash| hash.to_string())
            .map_err(|_| AuthError::PasswordHash)
    }

    pub fn verify_password(&self, password: &str, hash: &str) -> Result<(), AuthError> {
        let parsed = PasswordHash::new(hash).map_err(|_| AuthError::InvalidCredentials)?;
        Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .map_err(|_| AuthError::InvalidCredentials)
    }

    pub fn issue_access_token(
        &self,
        user_id: &str,
        project_id: &str,
        role: &str,
        session_id: &str,
    ) -> Result<(String, i64), AuthError> {
        let now = Utc::now().timestamp();
        let exp = now + self.access_ttl_seconds;
        let claims = AuthClaims {
            iss: self.issuer.clone(),
            aud: self.audience.clone(),
            sub: user_id.to_string(),
            exp: exp as usize,
            nbf: now as usize,
            iat: now as usize,
            jti: Uuid::new_v4().to_string(),
            project_id: project_id.to_string(),
            role: role.to_string(),
            session_id: session_id.to_string(),
        };

        let token = encode(&Header::new(Algorithm::HS256), &claims, &self.encoding_key)
            .map_err(|_| AuthError::TokenGeneration)?;

        Ok((token, self.access_ttl_seconds))
    }

    pub fn verify_access_token(&self, token: &str) -> Result<AuthClaims, AuthError> {
        let mut validation = Validation::new(Algorithm::HS256);
        validation.set_audience(&[&self.audience]);
        validation.set_issuer(&[&self.issuer]);

        decode::<AuthClaims>(token, &self.decoding_key, &validation)
            .map(|token_data| token_data.claims)
            .map_err(|_| AuthError::TokenVerification)
    }

    pub fn generate_refresh_token(&self) -> RefreshTokenMaterial {
        let token: String = rand::thread_rng()
            .sample_iter(&Alphanumeric)
            .take(64)
            .map(char::from)
            .collect();
        let token_hash = hash_token(&token);
        let expires_at = Utc::now() + chrono::Duration::seconds(self.refresh_ttl_seconds);

        RefreshTokenMaterial {
            token,
            token_hash,
            expires_at,
        }
    }

    pub fn build_token_pair(
        &self,
        user_id: &str,
        project_id: &str,
        role: &str,
        session_id: &str,
    ) -> Result<(TokenPair, RefreshTokenMaterial), AuthError> {
        let refresh = self.generate_refresh_token();
        let (access_token, expires_in) = self.issue_access_token(user_id, project_id, role, session_id)?;

        Ok((
            TokenPair {
                access_token,
                refresh_token: refresh.token.clone(),
                token_type: "Bearer".to_string(),
                expires_in,
            },
            refresh,
        ))
    }

    pub fn generate_one_time_token(&self) -> String {
        rand::thread_rng()
            .sample_iter(&Alphanumeric)
            .take(48)
            .map(char::from)
            .collect()
    }

    pub fn hash_token(&self, token: &str) -> String {
        hash_token(token)
    }
}

pub fn hash_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use vortabase_core::config::AuthConfig;

    fn test_auth_service() -> AuthService {
        let cfg = AuthConfig {
            issuer: "test-issuer".to_string(),
            audience: "test-audience".to_string(),
            jwt_secret: "super-secret-test-key".to_string(),
            access_ttl_seconds: 900,
            refresh_ttl_seconds: 3600,
        };

        AuthService::new(&cfg)
    }

    #[test]
    fn password_hash_and_verify_roundtrip() {
        let auth = test_auth_service();
        let hash = auth.hash_password("correct horse battery staple").unwrap();
        assert!(auth
            .verify_password("correct horse battery staple", &hash)
            .is_ok());
        assert!(auth.verify_password("wrong", &hash).is_err());
    }

    #[test]
    fn access_token_roundtrip() {
        let auth = test_auth_service();
        let (token, _ttl) = auth
            .issue_access_token("usr_1", "proj_default", "owner", "ses_1")
            .unwrap();

        let claims = auth.verify_access_token(&token).unwrap();
        assert_eq!(claims.sub, "usr_1");
        assert_eq!(claims.project_id, "proj_default");
        assert_eq!(claims.role, "owner");
        assert_eq!(claims.session_id, "ses_1");
    }

    #[test]
    fn token_hash_is_stable() {
        let value = "abc123";
        assert_eq!(hash_token(value), hash_token(value));
        assert_ne!(hash_token(value), hash_token("abc124"));
    }
}
