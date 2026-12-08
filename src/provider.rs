use laravel::config::{Config, Env};
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;

use crate::{Azure, AzureConfig};

/// Registers [`Azure`], the application's Azure clients, and the `azure:whoami` command.
///
/// Register it in `src/app.rs`:
///
/// ```no_run
/// use laravel::Application;
///
/// let app = Application::configure().with_providers(|providers| {
///     providers.add(laravel_azure::AzureServiceProvider);
/// });
/// # let _ = app;
/// ```
///
/// The credentials are built the first time a client is asked for, so an application that never
/// calls Azure never looks for them.
#[derive(Debug, Clone, Copy, Default)]
pub struct AzureServiceProvider;

impl ServiceProvider for AzureServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));

        app.singleton(|app: Container| async move {
            Azure::new(app.config().section::<AzureConfig>().clone())
        });
    }
}
