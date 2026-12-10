const API_TOKEN_PREFIX: &str = "rill_api_";

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ApiTokenScope {
    Read,
    Setup,
}

impl ApiTokenScope {
    fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Setup => "setup",
        }
    }
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiTokenView {
    pub id: String,
    pub name: String,
    pub scope: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub revoked_at: Option<i64>,
}

impl AuthService {
    pub fn create_api_token(
        &self,
        principal: &Principal,
        name: &str,
        scope: ApiTokenScope,
        expires_in_days: u16,
    ) -> Result<(ApiTokenView, Secret), AuthError> {
        principal.require_browser()?;
        let name = name.trim();
        if !(1..=80).contains(&name.chars().count())
            || name.chars().any(char::is_control)
            || !(1..=365).contains(&expires_in_days)
        {
            return Err(AuthError::InvalidInput);
        }
        let secret = Secret(format!("{API_TOKEN_PREFIX}{}", random_token()?));
        let hash = hash_secret(secret.expose().as_bytes());
        let created_at = now()?;
        let token = ApiTokenView {
            id: Uuid::new_v4().to_string(),
            name: name.to_owned(),
            scope: scope.as_str().to_owned(),
            created_at,
            expires_at: created_at.saturating_add(days_to_seconds(u64::from(expires_in_days))),
            revoked_at: None,
        };
        let mut connection = self.pool.connection()?;
        let transaction = connection.transaction()?;
        transaction.execute(
            "INSERT INTO personal_api_tokens(id,user_id,name,token_hash,scope,created_at,expires_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![
                token.id,
                principal.user.id,
                token.name,
                hash.as_slice(),
                token.scope,
                token.created_at,
                token.expires_at
            ],
        )?;
        audit(
            &transaction,
            Some(&principal.user.id),
            Some(&principal.session_id),
            "api_token.created",
            "personal_api_token",
            Some(&token.id),
        )?;
        transaction.commit()?;
        Ok((token, secret))
    }

    pub fn list_api_tokens(&self, principal: &Principal) -> Result<Vec<ApiTokenView>, AuthError> {
        principal.require_browser()?;
        let connection = self.pool.connection()?;
        let mut query = connection.prepare(
            "SELECT id,name,scope,created_at,expires_at,revoked_at FROM personal_api_tokens
             WHERE user_id=?1 ORDER BY created_at DESC,id",
        )?;
        Ok(query
            .query_map([&principal.user.id], |row| {
                Ok(ApiTokenView {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    scope: row.get(2)?,
                    created_at: row.get(3)?,
                    expires_at: row.get(4)?,
                    revoked_at: row.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn revoke_api_token(&self, principal: &Principal, id: &str) -> Result<bool, AuthError> {
        principal.require_browser()?;
        let mut connection = self.pool.connection()?;
        let transaction = connection.transaction()?;
        let revoked = transaction.execute(
            "UPDATE personal_api_tokens SET revoked_at=?3
             WHERE id=?1 AND user_id=?2 AND revoked_at IS NULL",
            params![id, principal.user.id, now()?],
        )? != 0;
        if revoked {
            audit(
                &transaction,
                Some(&principal.user.id),
                Some(&principal.session_id),
                "api_token.revoked",
                "personal_api_token",
                Some(id),
            )?;
        }
        transaction.commit()?;
        Ok(revoked)
    }

    pub fn api_token_principal(
        &self,
        secret: &str,
        required: ApiTokenScope,
    ) -> Result<Principal, AuthError> {
        if !secret.starts_with(API_TOKEN_PREFIX) || secret.len() != API_TOKEN_PREFIX.len() + 43 {
            return Err(AuthError::InvalidSession);
        }
        let hash = hash_secret(secret.as_bytes());
        let connection = self.pool.connection()?;
        let (id, mut user, scope): (String, User, String) = connection
            .query_row(
                "SELECT t.id,u.id,u.username,u.email,u.role,u.disabled,t.scope
                 FROM personal_api_tokens t JOIN users u ON u.id=t.user_id
                 WHERE t.token_hash=?1 AND t.revoked_at IS NULL AND t.expires_at>?2 AND u.disabled=0",
                params![hash.as_slice(), now()?],
                |row| Ok((row.get(0)?, user_from_offset(row, 1)?, row.get(6)?)),
            )
            .optional()?
            .ok_or(AuthError::InvalidSession)?;
        if required == ApiTokenScope::Setup && scope != "setup" {
            return Err(AuthError::Forbidden);
        }
        user.role = Role::User;
        Ok(Principal {
            user,
            session_id: id,
            kind: SessionKind::ApiToken,
        })
    }
}
