use serde::Deserialize;

#[derive(Deserialize)]
pub(crate) struct SearchQuery {
    pub(crate) q: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct InstallQuery {
    pub(crate) lang: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct NewThreadQuery {
    pub(crate) cat: Option<i64>,
}

#[derive(Deserialize)]
pub(crate) struct PageQuery {
    pub(crate) page: Option<usize>,
}

#[derive(Deserialize)]
pub(crate) struct ThreadSortQuery {
    pub(crate) view: Option<String>,
    pub(crate) page: Option<usize>,
}

#[derive(Deserialize)]
pub(crate) struct CsrfOnlyForm {
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct SignatureForm {
    pub(crate) signature: String,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct ResolveReportForm {
    pub(crate) resolution: String,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct EditPostForm {
    pub(crate) body: String,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct MemberActionForm {
    pub(crate) enable: String,
    pub(crate) redirect: Option<String>,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct AdminSetupForm {
    pub(crate) forum_name: String,
    pub(crate) forum_logo_url: String,
    pub(crate) language: String,
    pub(crate) username: String,
    pub(crate) email: String,
    pub(crate) password: String,
    pub(crate) password_confirm: String,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct AdminLoginForm {
    pub(crate) login: String,
    pub(crate) password: String,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct RegisterForm {
    pub(crate) username: String,
    pub(crate) email: String,
    pub(crate) password: String,
    pub(crate) password_confirm: String,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct LogoutForm {
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct AdminSettingsForm {
    pub(crate) forum_name: String,
    pub(crate) forum_logo_url: String,
    pub(crate) language: String,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct NewCategoryForm {
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) csrf_token: String,
}
