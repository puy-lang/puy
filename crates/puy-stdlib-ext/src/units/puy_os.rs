//! The Rust part of `Puy.OS`: the unit `Puy.OS.Native`, which the Pascal unit uses in its
//! `implementation` part (specification: `docs/spec/stdlib/Puy.OS/README.md`).
//!
//! - The process ID and the number of processors come from the host's `Os`; without it they are
//!   the fixed values of requirements §5.8 (0 and 1), not an exception.
//! - Writing an environment variable changes the isolate's own table, never the process's
//!   variables (`docs/design/stdlib.md` 3.4.3; `CallCtx::set_env_var`). Reading sees the table
//!   first, as `GetEnvironmentVariable` does.

#[puy_ext::pascal_module(unit = "Puy.OS.Native")]
pub mod native {
    use puy_ext::prelude::*;

    /// The process ID (`Os.process_id`); 0 without the OS information.
    #[pascal_function]
    pub fn process_id(ctx: &mut CallCtx<'_>) -> Result<u32, PasError> {
        match ctx.host().os.as_deref_mut() {
            Some(os) => os.process_id().map_err(PasError::from),
            None => Ok(0),
        }
    }

    /// The number of logical processors the process may use (`Os.cpu_count`); 1 without the OS
    /// information. Kept within `Integer`.
    #[pascal_function]
    pub fn processor_count(ctx: &mut CallCtx<'_>) -> Result<i32, PasError> {
        let n = match ctx.host().os.as_deref_mut() {
            Some(os) => os.cpu_count().map_err(PasError::from)?,
            None => 1,
        };
        Ok(i32::try_from(n.max(1)).unwrap_or(i32::MAX))
    }

    #[pascal_record(name = "TNativeUserInfo")]
    pub struct UserInfo {
        pub name: String,
        pub user_id: i64,
        pub group_id: i64,
        pub home_dir: String,
        pub sid: String,
    }

    /// The process user (`Os.user_info`), with empty strings and -1 for unknown fields.
    #[pascal_function]
    pub fn user_info(ctx: &mut CallCtx<'_>) -> Result<UserInfo, PasError> {
        let user = match ctx.host().os.as_deref_mut() {
            Some(os) => os.user_info()?,
            None => Default::default(),
        };
        Ok(UserInfo {
            name: user.name,
            user_id: user.user_id.map_or(-1, i64::from),
            group_id: user.group_id.map_or(-1, i64::from),
            home_dir: user.home_dir,
            sid: user.sid,
        })
    }

    /// The host name (`Os.host_name`), or an empty string without the OS information.
    #[pascal_function]
    pub fn host_name(ctx: &mut CallCtx<'_>) -> Result<String, PasError> {
        match ctx.host().os.as_deref_mut() {
            Some(os) => os.host_name().map_err(PasError::from),
            None => Ok(String::new()),
        }
    }

    /// The path of the running executable (`Os.executable_path`), or an empty string without the
    /// OS information.
    #[pascal_function]
    pub fn executable_path(ctx: &mut CallCtx<'_>, resolve_links: bool) -> Result<String, PasError> {
        match ctx.host().os.as_deref_mut() {
            Some(os) => os.executable_path(resolve_links).map_err(PasError::from),
            None => Ok(String::new()),
        }
    }

    /// Sets an environment variable for this isolate.
    #[pascal_function]
    pub fn set_env(ctx: &mut CallCtx<'_>, name: &str, value: &str) -> Result<(), PasError> {
        ctx.set_env_var(name, Some(value))
    }

    /// Removes an environment variable for this isolate.
    #[pascal_function]
    pub fn remove_env(ctx: &mut CallCtx<'_>, name: &str) -> Result<(), PasError> {
        ctx.set_env_var(name, None)
    }

    /// One variable of the list.
    #[pascal_record(name = "TNativeEnvVar")]
    pub struct EnvVar {
        pub name: String,
        pub value: String,
    }

    /// Every environment variable as the isolate sees it.
    #[pascal_function]
    pub fn env_vars(ctx: &mut CallCtx<'_>) -> Result<Vec<EnvVar>, PasError> {
        Ok(ctx
            .env_vars()?
            .into_iter()
            .map(|(name, value)| EnvVar { name, value })
            .collect())
    }
}
