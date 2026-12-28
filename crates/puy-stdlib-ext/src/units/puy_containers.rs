//! The host boundary for `Puy.Containers`: the changes to the mounts, the root, the host name and
//! the devices of the process. The Pascal unit has checked the arguments.

#[puy_ext::pascal_module(unit = "Puy.Containers.Native")]
pub mod native {
    use std::future::Future;

    use puy_ext::prelude::*;
    use puy_ext::{CONTAINERS_UNSUPPORTED, ContainerChange, HostError, HostErrorKind, MountTarget, OwnedOsHandle};

    #[pascal_class(name = "TScopeHandle", unit = "System.IOUtils.Native")]
    pub type ScopeHandle = crate::system_ioutils::native::ScopeHandle;

    /// Where in a `TDirectoryScope` a mount goes, held open since its name was checked.
    #[pascal_class(name = "TMountPlace")]
    pub struct Place {
        handle: OwnedOsHandle,
        /// The name in the directory `handle`; none for what `handle` is itself.
        name: Option<String>,
    }

    fn failure(error: &HostError, what: &str) -> PasError {
        let detail = match error.kind {
            // Says what is missing
            HostErrorKind::Unsupported => &error.message,
            _ => error.fixed_text(),
        };
        PasError::host(error, format!("cannot {what}: {detail}"))
    }

    fn change(
        ctx: &mut CallCtx<'_>,
        change: ContainerChange<'_>,
        what: &str,
    ) -> Result<(), PasError> {
        ctx.host().process()?.change_container(change).map_err(|error| failure(&error, what))
    }

    /// Refuses `what` on the systems other than Linux, for what is written in Pascal.
    #[pascal_function]
    pub fn require_linux(ctx: &mut CallCtx<'_>, what: &str) -> Result<(), PasError> {
        ctx.host().process()?;
        if cfg!(target_os = "linux") {
            return Ok(());
        }
        Err(failure(&HostError::unsupported(CONTAINERS_UNSUPPORTED), what))
    }

    /// Finds `name` in `scope`: to mount on, or `mounted`, to unmount.
    #[pascal_function(cancel = "complete")]
    pub fn open_place(
        scope: PasObj<ScopeHandle>,
        name: &str,
        mounted: bool,
        what: &str,
    ) -> impl Future<Output = Result<Place, PasError>> + 'static {
        let what = what.to_string();
        let name = name.to_string();
        async move {
            let found = if mounted {
                let parent = scope.borrow_mut()?.scope()?.os_parent(&name);
                parent.await.map(|(handle, name)| Place { handle, name: Some(name) })
            } else {
                let target = scope.borrow_mut()?.scope()?.os_target(&name);
                target.await.map(|handle| Place { handle, name: None })
            };
            found.map_err(|error| failure(&error, &what))
        }
    }

    /// What to mount on: `place`, or the path `target` without one.
    fn target_of<'a>(place: Option<&'a Place>, target: &'a str) -> MountTarget<'a> {
        match place {
            Some(place) => MountTarget::Open(&place.handle),
            None => MountTarget::Path(target),
        }
    }

    #[pascal_function]
    #[allow(clippy::too_many_arguments, reason = "those of mount(2), and what to say of them")]
    pub fn mount(
        ctx: &mut CallCtx<'_>,
        what: &str,
        kind: &str,
        source: &str,
        target: &str,
        place: Option<PasObj<Place>>,
        options: &str,
        flags: u32,
    ) -> Result<(), PasError> {
        let place = place.as_ref().map(|place| place.borrow()).transpose()?;
        let target = target_of(place.as_deref(), target);
        change(ctx, ContainerChange::Mount { kind, source, target, options, flags }, what)
    }

    #[pascal_function]
    pub fn bind(
        ctx: &mut CallCtx<'_>,
        what: &str,
        source: &str,
        target: &str,
        place: Option<PasObj<Place>>,
        flags: u32,
        recursive: bool,
    ) -> Result<(), PasError> {
        let place = place.as_ref().map(|place| place.borrow()).transpose()?;
        let target = target_of(place.as_deref(), target);
        change(ctx, ContainerChange::Bind { source, target, flags, recursive }, what)
    }

    #[pascal_function]
    pub fn unmount(
        ctx: &mut CallCtx<'_>,
        what: &str,
        target: &str,
        detach: bool,
    ) -> Result<(), PasError> {
        change(ctx, ContainerChange::Unmount { parent: None, target, detach }, what)
    }

    // The class needs a method: without one, a function cannot return it (M7-176)
    #[pascal_methods]
    impl Place {
        /// Unmounts what [`open_place`] found as `mounted`.
        pub fn unmount(
            &self,
            ctx: &mut CallCtx<'_>,
            what: &str,
            detach: bool,
        ) -> Result<(), PasError> {
            let parent = Some(&self.handle);
            let target = self.name.as_deref().expect("the Pascal unit opened the place as mounted");
            change(ctx, ContainerChange::Unmount { parent, target, detach }, what)
        }
    }

    #[pascal_function]
    pub fn make_private(ctx: &mut CallCtx<'_>, target: &str) -> Result<(), PasError> {
        let what = format!("make the mounts under `{target}` private");
        change(ctx, ContainerChange::MakePrivate { target }, &what)
    }

    /// `outside` is the mount namespace of the program that started this one, or empty.
    #[pascal_function]
    pub fn switch_root(ctx: &mut CallCtx<'_>, root: &str, outside: &str) -> Result<(), PasError> {
        let what = format!("switch the root to `{root}`");
        if !outside.is_empty() && ctx.host().process()?.mount_namespace().as_deref() == Some(outside) {
            return Err(PasError::new("EInvalidOperation", format!(
                "cannot {what}: this process is in the mount namespace of the program that started it",
            )));
        }
        change(ctx, ContainerChange::SwitchRoot { root }, &what)
    }

    #[pascal_function]
    pub fn set_host_name(ctx: &mut CallCtx<'_>, name: &str) -> Result<(), PasError> {
        let what = format!("set the host name to `{name}`");
        change(ctx, ContainerChange::SetHostName { name }, &what)
    }

    #[pascal_function]
    pub fn make_device(
        ctx: &mut CallCtx<'_>,
        path: &str,
        block: bool,
        major: u32,
        minor: u32,
        permissions: u32,
    ) -> Result<(), PasError> {
        let what = format!("create the device `{path}`");
        change(ctx, ContainerChange::MakeDevice { path, block, major, minor, permissions }, &what)
    }
}
