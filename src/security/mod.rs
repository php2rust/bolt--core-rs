//! Port of `src/Security`, and of `config/packages/security.yaml` of
//! `bolt/project`: who can sign in, and what each user can do.

use std::sync::{Arc, LazyLock, Once, OnceLock, Weak};

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::{PhpArray, Thrown};
use php2rs_doctrine_orm::object;
use symfony_cache::FilesystemAdapter;
use symfony_doctrine_bridge::security::user::entity_user::EntityUser;
use symfony_doctrine_bridge::security::user::entity_user_provider::EntityUserProvider;
use symfony_event_dispatcher::EventDispatcher;
use symfony_http_foundation::chain_request_matcher::ChainRequestMatcher;
use symfony_http_foundation::request_matcher::path_request_matcher::PathRequestMatcher;
use symfony_http_foundation::request_matcher_interface::RequestMatcherInterface;
use symfony_http_foundation::session::storage::mock_file_session_storage::register_classes;
use symfony_http_kernel::event::ResponseEvent;
use symfony_http_kernel::http_kernel::KernelEvents;
use symfony_password_hasher::PasswordHasherFactory;
use symfony_property_access::PropertyAccess;
use symfony_rate_limiter::RateLimiterFactory;
use symfony_rate_limiter::storage::cache_storage::CacheStorage;
use symfony_security_core::authentication::AuthenticationTrustResolver;
use symfony_security_core::authorization::authorization_checker::AuthorizationCheckerObject;
use symfony_security_core::authorization::expression_language::{Evaluate, expression_language};
use symfony_security_core::authorization::voter::expression_voter::ExpressionVoter;
use symfony_security_core::authorization::voter::{AuthenticatedVoter, RoleVoter, VoterInterface};
use symfony_security_core::authorization::{
    AccessDecisionManager, AccessDecisionManagerInterface, AuthorizationChecker,
};
use symfony_security_core::role::role_hierarchy::RoleHierarchy;
use symfony_security_core::signature::SignatureHasher;
use symfony_security_core::user::in_memory_user_checker::InMemoryUserChecker;
use symfony_security_core::user::user_checker_interface::UserCheckerInterface;
use symfony_security_core::user::user_interface::UserRef;
use symfony_security_http::access_map::AccessMap;
use symfony_security_http::authentication::authenticator_manager::{
    AuthenticatorInterface, AuthenticatorManager, AuthenticatorObject,
};
use symfony_security_http::authentication::expose_security_level::ExposeSecurityLevel;
use symfony_security_http::authenticator::http_basic_authenticator::HttpBasicAuthenticator;
use symfony_security_http::authenticator::remember_me_authenticator::RememberMeAuthenticator;
use symfony_security_http::entry_point::AuthenticationEntryPointInterface;
use symfony_security_http::event::CheckPassportEvent;
use symfony_security_http::event_listener::{
    CheckCredentialsListener, CheckRememberMeConditionsListener, CsrfProtectionListener,
    CsrfTokenClearingLogoutListener, DefaultLogoutListener, LoginThrottlingListener,
    PasswordMigratingListener, RememberMeListener, SessionStrategyListener, UserCheckerListener,
    UserNotFoundPasswordCheckListener, UserProviderListener,
};
use symfony_security_http::firewall::{
    AccessListener, AuthenticatorManagerListener, ContextListener, ExceptionListener,
    ExceptionListenerOptions, FirewallListenerInterface, LogoutListener, LogoutOptions,
    SwitchUserListener,
};
use symfony_security_http::firewall_map::{FirewallListeners, FirewallMap};
use symfony_security_http::http_utils::HttpUtils;
use symfony_security_http::rate_limiter::DefaultLoginRateLimiter;
use symfony_security_http::remember_me::{
    RememberMeHandlerInterface, RememberMeOptions, SignatureRememberMeHandler,
};
use symfony_security_http::session::{
    SessionAuthenticationStrategy, SessionAuthenticationStrategyInterface,
};
use symfony_security_http::{Firewall, php};

use crate::configuration::Config;
use crate::doctrine::registry::Registry;
use crate::entity::{Entity, Outcome, User};
use crate::events::{listen, subscribe};
use crate::routing::RouteMatcher;
use crate::services::Services;

mod authenticator;
mod http;
pub mod logout;
pub mod reset_password;
pub mod subscribers;

pub use subscribers::register_for_site;
pub mod user_agent;
mod user_checker;
pub mod voters;

/// The parameter of the request that changes the user.
const REMEMBER_ME: &str = "REMEMBERME";
/// How many wrong passwords one visitor can give in a minute.
const ATTEMPTS: i64 = 5;

/// The roles that a role includes.
const ROLES: [(&str, &[&str]); 6] = [
    ("ROLE_DEVELOPER", &["ROLE_ADMIN", "ROLE_CAN_SWITCH_USER"]),
    ("ROLE_ADMIN", &["ROLE_CHIEF_EDITOR"]),
    ("ROLE_CHIEF_EDITOR", &["ROLE_EDITOR"]),
    ("ROLE_EDITOR", &["ROLE_USER"]),
    ("ROLE_USER", &[]),
    ("ROLE_WEBSERVICE", &[]),
];

/// The settings of the sign-in.
#[derive(Clone, Debug)]
pub struct SecurityOptions {
    /// `bolt.backend_url`: the path of the control panel.
    pub backend_url: String,
    /// `app_locales`, with `|` between them.
    pub locales: String,
    /// The folder for the counters of the wrong passwords.
    pub cache_folder: String,
}

/// The user of Bolt behind a user of the Security component.
pub fn user_entity(user: &UserRef) -> Option<User> {
    User::of(&EntityUser::object(user))
}

/// The other way around.
pub fn entity_user(user: &User) -> UserRef {
    EntityUser::user(Arc::clone(user.object()))
}

/// The error of a part of Symfony as a PHP exception.
fn refused(error: &(impl std::error::Error + ?Sized)) -> Thrown {
    Thrown::new("LogicException", error.to_string(), 0)
}

const AUTHORIZATION_CHECKER: &str =
    "Symfony\\Component\\Security\\Core\\Authorization\\AuthorizationChecker";

/// `security.expression_language`, for `is_granted(expression('...'))`.
fn language() -> Option<Arc<dyn Evaluate>> {
    static LANGUAGE: LazyLock<Option<Arc<dyn Evaluate>>> = LazyLock::new(|| {
        let language = expression_language(None, &[]).ok()?;
        Some(Arc::new(language))
    });
    LANGUAGE.clone()
}

/// What the site asks to know if a user can do something.
#[derive(Clone)]
pub struct Access {
    /// `security.authorization_checker`.
    pub checker: Arc<AuthorizationChecker>,
    decisions: Arc<dyn AccessDecisionManagerInterface>,
}

impl Access {
    /// The voters of Symfony and of Bolt, for the user in `tokens`.
    pub fn new(
        config: &Arc<Config>,
        tokens: Arc<dyn symfony_security_core::authentication::token::storage::token_storage::TokenStorageInterface>,
    ) -> Self {
        let decisions = OnceLock::new();
        let checker = Arc::new_cyclic(|checker: &Weak<AuthorizationChecker>| {
            let roles = ROLES.map(|(role, included)| {
                let included = included.iter().map(|&role| role.to_owned()).collect();
                (role.to_owned(), included)
            });
            let roles = RoleHierarchy::new(roles.to_vec());
            let resolver = AuthenticationTrustResolver::default();
            let mut voters: Vec<Box<dyn VoterInterface>> = vec![
                Box::new(AuthenticatedVoter::new(Box::new(resolver))),
                Box::new(RoleVoter::with_hierarchy(Box::new(roles.clone()), "ROLE_")),
            ];
            if let Some(language) = language() {
                let own = Arc::new(voters::Checker(Weak::clone(checker)));
                let own = AuthorizationCheckerObject::value(AUTHORIZATION_CHECKER, own);
                let voter = ExpressionVoter::new(language, None, own, Some(Arc::new(roles)));
                voters.push(Box::new(voter));
            }
            voters.extend(voters::all(&voters::Checker(Weak::clone(checker)), config));
            let manager: Arc<dyn AccessDecisionManagerInterface> =
                Arc::new(AccessDecisionManager::new(voters, None));
            let manager = decisions.get_or_init(|| manager);
            AuthorizationChecker::new(tokens, Arc::clone(manager))
        });
        let decisions = decisions
            .into_inner()
            .unwrap_or_else(|| Arc::new(AccessDecisionManager::new(Vec::new(), None)));
        Self { checker, decisions }
    }
}

/// The parts that the firewalls share.
struct Parts<'a> {
    services: &'a Arc<Services>,
    kernel: &'a EventDispatcher,
    options: &'a SecurityOptions,
    http_utils: Arc<HttpUtils>,
    provider: Arc<EntityUserProvider>,
    hashers: Arc<PasswordHasherFactory>,
}

/// `security.firewall`: the listener that signs a user in, and stops a visitor
/// who may not see a page.
/// It adds the listener that keeps the user in the session to the events of
/// the kernel.
pub fn firewall(
    kernel: &EventDispatcher,
    services: &Arc<Services>,
    matcher: &RouteMatcher,
    options: &SecurityOptions,
) -> Outcome<Arc<Firewall>> {
    let registry = Arc::new(Registry(Arc::clone(services.manager())));
    let provider = EntityUserProvider::new(registry, User::CLASS, Some("username"), None);
    register_session_classes();
    let http_utils = http::utils(services.urls(), matcher);
    services.set_http_utils(Arc::clone(&http_utils));
    let parts = Parts {
        services,
        kernel,
        options,
        http_utils,
        provider: Arc::new(provider),
        hashers: services.hashers(),
    };
    let mut map = FirewallMap::new();
    let no_security = "^/(_(profiler|wdt)|css|images|js)/";
    map.add(Some(path(no_security)), FirewallListeners::default());
    map.add(Some(path("^/api")), parts.api()?);
    map.add(Some(path("^/")), parts.main()?);
    Ok(Arc::new(Firewall::new(Arc::new(map))))
}

/// Lets a session give back its user, and the error of a wrong sign-in.
fn register_session_classes() {
    static REGISTERED: Once = Once::new();
    REGISTERED.call_once(|| {
        EntityUser::register();
        register_classes(|classes| {
            php::allow_classes(classes);
            php::allow_exception(classes, user_checker::DISABLED, user_checker::disabled);
        });
    });
}

fn path(expression: &str) -> Arc<dyn RequestMatcherInterface> {
    let matcher: Arc<dyn RequestMatcherInterface> = Arc::new(PathRequestMatcher::new(expression));
    Arc::new(ChainRequestMatcher::new([matcher]))
}

impl Parts<'_> {
    /// The firewall of the API: a user gives the name and the password with
    /// each request.
    fn api(&self) -> Outcome<FirewallListeners> {
        let name = "api";
        let checker: Arc<dyn UserCheckerInterface> = Arc::new(InMemoryUserChecker);
        let dispatcher = Arc::new(EventDispatcher::new());
        self.before_users(&dispatcher, name)?;
        self.after_users(&dispatcher, &checker)?;
        let basic = Arc::new(HttpBasicAuthenticator::new(
            "Secured Area",
            self.provider.clone(),
            None,
        ));
        let entry_point: Arc<dyn AuthenticationEntryPointInterface> = basic.clone();
        Ok(FirewallListeners {
            authentication: vec![
                self.current(name),
                self.context(name, &dispatcher)?,
                self.authenticators(&[basic], name, &dispatcher),
                self.access()?,
            ],
            exception: Some(self.exceptions(name, entry_point)),
            logout: None,
        })
    }

    /// The firewall of the pages.
    fn main(&self) -> Outcome<FirewallListeners> {
        let name = "main";
        let checker: Arc<dyn UserCheckerInterface> = Arc::new(user_checker::UserChecker);
        let dispatcher = Arc::new(EventDispatcher::new());
        self.before_users(&dispatcher, name)?;
        let remember_me = self.remember_me()?;
        let parameter = "login[remember_me]";
        subscribe(
            &dispatcher,
            Arc::new(RememberMeListener::new(Arc::clone(&remember_me), None)),
        )?;
        subscribe(
            &dispatcher,
            Arc::new(CheckRememberMeConditionsListener::new(
                false,
                Some(parameter),
                None,
            )),
        )?;
        let target = DefaultLogoutListener::new(Arc::clone(&self.http_utils), Some("bolt_login"));
        subscribe(&dispatcher, Arc::new(target))?;
        self.after_users(&dispatcher, &checker)?;

        let form = Arc::new(authenticator::LoginFormAuthenticator {
            services: Arc::clone(self.services),
            http_utils: Arc::clone(&self.http_utils),
        });
        let tokens = self.services.untracked_tokens();
        let remembered = RememberMeAuthenticator::new(remember_me, tokens, REMEMBER_ME, None);
        let logout = LogoutListener::new(
            self.services.tokens().clone(),
            Arc::clone(&self.http_utils),
            dispatcher.clone(),
            LogoutOptions {
                logout_path: Some(logout::ROUTE.to_owned()),
                ..LogoutOptions::default()
            },
            None,
        );
        let entry_point = Arc::new(authenticator::EntryPoint(Arc::clone(self.services)));
        Ok(FirewallListeners {
            authentication: vec![
                self.current(name),
                self.context(name, &dispatcher)?,
                self.authenticators(&[form, Arc::new(remembered)], name, &dispatcher),
                self.switch_user(&checker, name, &dispatcher)?,
                self.access()?,
            ],
            exception: Some(self.exceptions(name, entry_point)),
            logout: Some(Arc::new(logout)),
        })
    }

    /// The listeners of all firewalls that come before those of one firewall.
    fn before_users(&self, dispatcher: &EventDispatcher, firewall: &str) -> Outcome<()> {
        let storage = self.services.csrf_storage();
        let strategy: Arc<dyn SessionAuthenticationStrategyInterface> =
            Arc::new(SessionAuthenticationStrategy::new(
                SessionAuthenticationStrategy::MIGRATE,
                Some(storage),
            ));
        subscribe(dispatcher, Arc::new(SessionStrategyListener::new(strategy)))?;
        let limiter = Arc::new(self.limiter(firewall)?);
        let requests = self.services.requests().clone();
        subscribe(
            dispatcher,
            Arc::new(LoginThrottlingListener::new(requests, limiter, false, None)),
        )
    }

    /// The listeners that check a user, and those of Bolt.
    fn after_users(
        &self,
        dispatcher: &EventDispatcher,
        checker: &Arc<dyn UserCheckerInterface>,
    ) -> Outcome<()> {
        let hashers = self.hashers.clone();
        let checker = UserCheckerListener::new(Arc::clone(checker), Some(hashers), false);
        subscribe(dispatcher, Arc::new(checker))?;
        let provider = UserProviderListener::new(self.provider.clone());
        listen(
            dispatcher,
            CheckPassportEvent::CLASS,
            1024,
            move |event: &mut CheckPassportEvent| {
                provider.check_passport(event);
                Ok(())
            },
        )?;
        subscribers::register(dispatcher, self.services)?;
        let unknown =
            UserNotFoundPasswordCheckListener::new(self.hashers.clone(), User::CLASS, false);
        subscribe(dispatcher, Arc::new(unknown))?;
        let credentials = CheckCredentialsListener::new(self.hashers.clone());
        subscribe(dispatcher, Arc::new(credentials))?;
        let migration = PasswordMigratingListener::new(self.hashers.clone());
        subscribe(dispatcher, Arc::new(migration))?;
        let csrf = CsrfProtectionListener::new(Arc::clone(self.services.csrf()));
        subscribe(dispatcher, Arc::new(csrf))?;
        let clearing = CsrfTokenClearingLogoutListener::new(self.services.csrf_storage());
        subscribe(dispatcher, Arc::new(clearing))
    }

    /// `login_throttling`.
    fn limiter(&self, firewall: &str) -> Outcome<DefaultLoginRateLimiter> {
        let factory = |scope: &str, limit: i64| {
            let pool = FilesystemAdapter::create(
                b"rate_limiter",
                0,
                Some(self.options.cache_folder.as_bytes()),
                None,
            )
            .map_err(|error| refused(&*error))?;
            let settings = php_array![
                "policy" => "fixed_window",
                "limit" => limit,
                "interval" => "1 minute",
                "id" => format!("_login_{scope}_{firewall}"),
            ];
            RateLimiterFactory::new(&settings, Arc::new(CacheStorage::new(pool)))
                .map(Arc::new)
                .map_err(|error| refused(&error))
        };
        let (global, local) = (
            factory("global", 5 * ATTEMPTS)?,
            factory("local", ATTEMPTS)?,
        );
        DefaultLoginRateLimiter::new(global, local, self.services.secret())
            .map_err(|error| error.to_thrown())
    }

    /// `remember_me`.
    fn remember_me(&self) -> Outcome<Arc<dyn RememberMeHandlerInterface>> {
        let hasher = SignatureHasher::new(
            Arc::new(PropertyAccess::create_property_accessor()),
            vec!["password".to_owned()],
            self.services.secret().as_bytes(),
            None,
            None,
        );
        let options = RememberMeOptions {
            name: REMEMBER_ME.to_owned(),
            lifetime: self.services.remember_lifetime(),
            secure: Some(true),
            samesite: Some("lax".to_owned()),
            remember_me_parameter: "login[remember_me]".to_owned(),
            ..RememberMeOptions::default()
        };
        Ok(Arc::new(SignatureRememberMeHandler::new(
            Arc::new(hasher.map_err(|error| error.to_thrown())?),
            self.provider.clone(),
            self.services.requests().clone(),
            options,
            None,
        )))
    }

    /// Reads the user from the session. After the answer of the kernel it
    /// writes the user into the session.
    fn current(&self, name: &'static str) -> Arc<dyn FirewallListenerInterface> {
        let generator = Arc::clone(self.services.logout_urls());
        Arc::new(logout::CurrentFirewall { name, generator })
    }

    fn context(
        &self,
        name: &str,
        dispatcher: &Arc<EventDispatcher>,
    ) -> Outcome<Arc<dyn FirewallListenerInterface>> {
        let tokens = self.services.tokens().clone();
        let track = Arc::new(move || tokens.enable_usage_tracking());
        let provider: Arc<
            dyn symfony_security_core::user::user_provider_interface::UserProviderInterface,
        > = self.provider.clone();
        let listener = ContextListener::new(
            self.services.untracked_tokens(),
            vec![provider],
            name,
            None,
            Some(dispatcher.clone()),
            None,
            Some(track),
        );
        let listener =
            listener.map_err(|error| symfony_http_kernel::exception::to_thrown(&*error))?;
        let listener =
            listener.with_classes(|classes| object::allow_unserialize(classes, User::CLASS));
        let writer = Arc::clone(&listener);
        listen(
            self.kernel,
            KernelEvents::RESPONSE,
            0,
            move |event: &mut ResponseEvent| writer.on_kernel_response(event),
        )?;
        Ok(listener)
    }

    fn authenticators(
        &self,
        authenticators: &[Arc<dyn AuthenticatorInterface>],
        name: &str,
        dispatcher: &Arc<EventDispatcher>,
    ) -> Arc<dyn FirewallListenerInterface> {
        let manager = AuthenticatorManager::new(
            authenticators
                .iter()
                .map(AuthenticatorObject::value)
                .collect(),
            self.services.tokens().clone(),
            dispatcher.clone(),
            name,
            None,
            ExposeSecurityLevel::None,
            Vec::new(),
        );
        Arc::new(AuthenticatorManagerListener::new(Arc::new(manager)))
    }

    /// `switch_user`: with `?_switch_user=NAME` a developer uses the site as
    /// another user.
    fn switch_user(
        &self,
        checker: &Arc<dyn UserCheckerInterface>,
        name: &str,
        dispatcher: &Arc<EventDispatcher>,
    ) -> Outcome<Arc<dyn FirewallListenerInterface>> {
        let listener = SwitchUserListener::new(
            self.services.tokens().clone(),
            self.provider.clone(),
            Arc::clone(checker),
            name,
            Arc::clone(&self.services.access().decisions),
        );
        let listener =
            listener.map_err(|error| symfony_http_kernel::exception::to_thrown(&*error))?;
        Ok(Arc::new(
            listener
                .with_role("CAN_SWITCH_USER")
                .with_dispatcher(Some(dispatcher.clone())),
        ))
    }

    /// `access_control`.
    fn access(&self) -> Outcome<Arc<dyn FirewallListenerInterface>> {
        let backend = &self.options.backend_url;
        let locales = &self.options.locales;
        let mut map = AccessMap::new();
        let mut add = |expression: String, attribute: &str| {
            map.add(
                Some(path(&expression)),
                PhpArray::list([attribute.into()]),
                None,
            );
        };
        add(format!("^{backend}/login$"), "PUBLIC_ACCESS");
        add(format!("^{backend}/reset-password"), "PUBLIC_ACCESS");
        for (end, attribute) in [
            ("/api", "ADMIN_API_ACCESS"),
            ("/_trans", "ADMIN_TRANSLATE_ACCESS"),
        ] {
            add(format!("^{backend}{end}"), attribute);
            add(format!("^/({locales}){backend}{end}"), attribute);
        }
        for start in [String::new(), format!("/({locales})")] {
            for end in ["$", "/"] {
                add(
                    format!("^{start}{backend}{end}"),
                    "IS_AUTHENTICATED_REMEMBERED",
                );
            }
        }
        let listener = AccessListener::new(
            self.services.tokens().clone(),
            Arc::clone(&self.services.access().decisions),
            Arc::new(map),
            false,
        );
        listener
            .map(|listener| Arc::new(listener) as _)
            .map_err(|error| symfony_http_kernel::exception::to_thrown(&*error))
    }

    fn exceptions(
        &self,
        name: &str,
        entry_point: Arc<dyn AuthenticationEntryPointInterface>,
    ) -> Arc<ExceptionListener> {
        ExceptionListener::new(
            self.services.tokens().clone(),
            Arc::new(AuthenticationTrustResolver::default()),
            Arc::clone(&self.http_utils),
            name,
            ExceptionListenerOptions {
                authentication_entry_point: Some(entry_point),
                ..ExceptionListenerOptions::default()
            },
        )
    }
}
