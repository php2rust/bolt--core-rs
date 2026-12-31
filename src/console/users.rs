//! Port of `AddUserCommand.php`, `DeleteUserCommand.php`,
//! `ListUsersCommand.php` and `ResetPasswordCommand.php` in `src/Command`.

use std::sync::Arc;
use std::time::Instant;

use php2rs_compatibility_tools::date::DateTimeImmutable;
use php2rs_compatibility_tools::value::{PhpArray, Value, ops};
use php2rs_doctrine_orm::run_now::run_now;
use symfony_console::command::command::Command;
use symfony_console::exception::{ConsoleError, Result};
use symfony_console::helper::table::Row;
use symfony_console::helper::table_cell::Cell;
use symfony_console::input::SuggestedValues;
use symfony_console::input::input::Input;
use symfony_console::input::input_option::{Shortcut, VALUE_IS_ARRAY, VALUE_OPTIONAL};
use symfony_console::output::output::{BufferedOutput, OutputInterface};
use symfony_console::question::question::{Callback, Question};
use symfony_console::style::symfony_style::SymfonyStyle;
use symfony_mime::Email;
use symfony_validator::validator::ValidatorInterface;

use crate::console::{
    Context, Definition, FAILURE, SUCCESS, flag, has_flag, optional_argument, program,
    required_argument, text_argument, thrown,
};
use crate::entity::{Entity, Outcome, User};
use crate::repository::user::{by_columns, first};
use crate::services::Services;
use crate::support::arr;
use crate::support::str::generate_password;
use crate::validation;

/// `app.notifications.email_sender` of `config/services.yaml`.
const SENDER: &str = "anonymous@example.com";

pub(super) fn definitions() -> Vec<Definition> {
    vec![
        Definition {
            help: include_str!("help/add_user.txt"),
            configure: configure_add,
            interact: Some(ask_for_user),
            ..Definition::new(
                "AddUser",
                "bolt:add-user",
                "Creates users and stores them in the database",
                add,
            )
        },
        Definition {
            help: include_str!("help/delete_user.txt"),
            configure: |command| {
                required_argument(command, "username", "The username of an existing user")
            },
            interact: Some(ask_for_deletion),
            ..Definition::new(
                "DeleteUser",
                "bolt:delete-user",
                "Deletes users from the database",
                delete,
            )
        },
        Definition {
            help: include_str!("help/list_users.txt"),
            configure: configure_list,
            ..Definition::new(
                "ListUsers",
                "bolt:list-users",
                "Lists all the existing users",
                list,
            )
        },
        Definition {
            configure: |command| required_argument(command, "username", "Username of the user"),
            ..Definition::new(
                "ResetPassword",
                "bolt:reset-password",
                "Reset password for a user.",
                reset_password,
            )
        },
    ]
}

fn configure_add(command: &mut Command) -> Result<()> {
    for (name, description) in [
        ("username", "The username of the new user"),
        ("password", "The plain password of the new user"),
        ("email", "The email of the new user"),
        ("display-name", "The display name of the new user"),
    ] {
        optional_argument(command, name, description)?;
    }
    for (name, description) in [
        (
            "admin",
            "If set, the user is created as an administrator (shortcut for `--roles=ROLE_ADMIN`)",
        ),
        (
            "developer",
            "If set, the user is created as a developer (shortcut for `--roles=ROLE_DEVELOPER`)",
        ),
    ] {
        flag(command, name, Shortcut::None, description)?;
    }
    command.add_option(
        "roles",
        Shortcut::None,
        Some(VALUE_IS_ARRAY | VALUE_OPTIONAL),
        "If set, provide a list of roles that the new user will be assigned",
        Value::Null,
        SuggestedValues::None,
    )?;
    Ok(())
}

/// The check of one property of a user, for a question.
fn check(context: &Context<'_>, property: &'static str) -> Result<Callback> {
    let validator = context.with_services(|services| Ok(validation::user::validator(services)))?;
    Ok(Arc::new(move |value: Value| {
        let errors = validator
            .validate_property_value(&User::CLASS.into(), property, &value, None)
            .map_err(|error| thrown(error.to_thrown()))?;
        match errors.iter().next() {
            Some(error) => Err(ConsoleError::InvalidArgument(
                error
                    .get_message()
                    .to_php_string()
                    .to_string_lossy()
                    .into_owned(),
            )),
            None => Ok(value),
        }
    }))
}

/// The question for a password, with a proposal.
fn password_question(context: &Context<'_>) -> Result<Question> {
    let proposal = generate_password().map_err(thrown)?;
    let mut question = Question::new("Password (input is hidden)", proposal);
    question.set_hidden(true)?;
    question.set_validator(Some(check(context, "plainPassword")?));
    Ok(question)
}

/// The roles that the options name.
fn option_roles(input: &Input) -> Result<Vec<String>> {
    let roles = arr::cast(&input.get_option("roles")?);
    let mut roles: Vec<String> = roles.values().map(arr::text).collect();
    for (name, role) in [("admin", "ROLE_ADMIN"), ("developer", "ROLE_DEVELOPER")] {
        if has_flag(input, name)? {
            roles.push(role.to_owned());
        }
    }
    Ok(roles)
}

/// `interact()` of `AddUserCommand`.
fn ask_for_user(
    context: &mut Context<'_>,
    input: &mut Input,
    output: &mut dyn OutputInterface,
) -> Result<()> {
    const ARGUMENTS: [(&str, &str, &str); 4] = [
        ("username", "Username", "username"),
        ("password", "Password", "plainPassword"),
        ("email", "Email", "email"),
        ("display-name", "Display Name", "displayName"),
    ];
    let given = ARGUMENTS.map(|(name, ..)| text_argument(input, name));
    let given = given.into_iter().collect::<Result<Vec<_>>>()?;
    if given.iter().all(Option::is_some) {
        return Ok(());
    }
    let mut style = SymfonyStyle::new(input, output)?;
    style.title("Add Bolt User Command")?;
    let example = format!(
        " $ {} bolt:add-user username password email@example.com DisplayName",
        program()
    );
    style.text(&[
        "If you prefer to not use this interactive wizard, provide the",
        "arguments required by this command as follows:",
        "",
        &example,
        "",
        "Now we'll ask you for the value of all the missing command arguments.",
    ])?;
    let mut answers = Vec::new();
    for ((name, label, property), given) in ARGUMENTS.into_iter().zip(given) {
        let is_password = name == "password";
        let answer = match given {
            Some(given) => {
                let shown = if is_password {
                    "*".repeat(given.chars().count())
                } else {
                    given.clone()
                };
                style.text(&[&format!(" > <info>{label}</info>: {shown}")])?;
                given.into()
            }
            None if is_password => style.ask_question(&password_question(context)?)?,
            None => style.ask(label, None, Some(check(context, property)?))?,
        };
        answers.push((name, answer));
    }
    let roles = ask_for_roles(context, input, &mut style)?;
    *context.written = style.last_written();
    for (name, answer) in answers {
        input.set_argument(name, answer)?;
    }
    input.set_option("roles", roles.into())
}

/// The roles of the options that a user can get, or the answer to a question.
fn ask_for_roles(
    context: &Context<'_>,
    input: &Input,
    style: &mut SymfonyStyle<'_>,
) -> Result<PhpArray> {
    let assignable = context.with_services(|services| {
        let roles = services.shared().config.get("permissions/assignable_roles");
        Ok(arr::cast(&roles.unwrap_or_default()))
    })?;
    let assignable: Vec<String> = assignable.values().map(arr::text).collect();
    let roles = option_roles(input)?;
    let (_, refused): (Vec<_>, Vec<_>) = roles.iter().partition(|role| assignable.contains(role));
    if !refused.is_empty() {
        let refused: Vec<&str> = refused.into_iter().map(String::as_str).collect();
        style.warning(&[&format!(
            "The role(s) [{}] are non-assignable and will be ignored. \
             Please check your config/permissions.yaml file.",
            refused.join(",")
        )])?;
    }
    let choices = || assignable.iter().map(|role| Value::from(role.as_str()));
    let accepted = choices().filter(|role| roles.contains(&arr::text(role)));
    let accepted = PhpArray::list(accepted);
    if !accepted.is_empty() {
        return Ok(accepted);
    }
    let question = Question::choice("Role", PhpArray::list(choices()), Value::Null)?;
    Ok(PhpArray::list([style.ask_question(&question)?]))
}

/// `execute()` of `AddUserCommand`.
fn add(
    context: &mut Context<'_>,
    input: &mut Input,
    output: &mut dyn OutputInterface,
) -> Result<i64> {
    let start = Instant::now();
    let mut roles: Vec<String> = Vec::new();
    for role in option_roles(input)? {
        if !roles.contains(&role) {
            roles.push(role);
        }
    }
    let argument = |name: &str| {
        text_argument(input, name)?.ok_or_else(|| {
            ConsoleError::Runtime(format!("Not enough arguments (missing: \"{name}\")."))
        })
    };
    let (name, password) = (argument("username")?, argument("password")?);
    let (email, display_name) = (argument("email")?, argument("display-name")?);
    let (user, id) = context.with_services(|services| {
        let user = User::new()?;
        user.write("displayName", display_name)?;
        user.set_username(&name)?;
        user.write("email", email)?;
        user.write("roles", PhpArray::list(roles.into_iter().map(Value::from)))?;
        user.write("locale", "en")?;
        user.write("backendTheme", "default")?;
        user.write("plainPassword", password.as_str())?;
        validate(services, &user)?;
        services.set_password(&user, &password)?;
        user.write("plainPassword", Value::Null)?;
        store(services, &user)?;
        Ok((described(&user)?, ops::to_int(&user.id()?)))
    })?;
    let mut style = SymfonyStyle::new(input, output)?;
    style.set_last_written(context.written);
    style.success(&[&format!("User was successfully created: {user}")])?;
    if style.output().is_verbose() {
        let time = start.elapsed().as_secs_f64() * 1000.0;
        style.comment(&[&format!(
            "New user database id: {id} / Elapsed time: {time:.2} ms"
        )])?;
    }
    Ok(SUCCESS)
}

/// `$validator->validate($user)`: the messages of all errors, as one error.
fn validate(services: &Services, user: &User) -> Outcome<()> {
    let errors = validation::user::validator(services)
        .validate(&user.value(), None, None)
        .map_err(|error| error.to_thrown())?;
    let messages: Vec<String> = errors
        .iter()
        .map(|error| {
            error
                .get_message()
                .to_php_string()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    if messages.is_empty() {
        return Ok(());
    }
    Err(ConsoleError::Runtime(messages.join(", ")).into_thrown())
}

fn store(services: &Services, user: &User) -> Outcome<()> {
    let manager = services.manager();
    manager.persist(user.object())?;
    run_now(manager.flush())
}

/// The name, the address and the roles of a user in one line.
fn described(user: &User) -> Outcome<String> {
    let (name, email) = (user.identifier()?, arr::text(&user.read("email")?));
    Ok(format!("{name} ({email}) [{}]", user.roles()?.join(",")))
}

/// `interact()` of `DeleteUserCommand`.
fn ask_for_deletion(
    context: &mut Context<'_>,
    input: &mut Input,
    output: &mut dyn OutputInterface,
) -> Result<()> {
    if text_argument(input, "username")?.is_some() {
        return Ok(());
    }
    let mut style = SymfonyStyle::new(input, output)?;
    style.title("Delete User Command Interactive Wizard")?;
    let example = format!(" $ {} bolt:delete-user username", program());
    style.text(&[
        "If you prefer to not use this interactive wizard, provide the",
        "arguments required by this command as follows:",
        "",
        &example,
        "",
        "Now we'll ask you for the value of all the missing command arguments.",
        "",
    ])?;
    let name = style.ask("Username", None, Some(check(context, "username")?))?;
    *context.written = style.last_written();
    input.set_argument("username", name)
}

/// `execute()` of `DeleteUserCommand`.
fn delete(
    context: &mut Context<'_>,
    input: &mut Input,
    output: &mut dyn OutputInterface,
) -> Result<i64> {
    let name = text_argument(input, "username")?.unwrap_or_default();
    let deleted = context.with_services(|services| {
        let manager = services.manager();
        let Some(user) = by_columns(manager, vec![("username", name.as_str().into())])? else {
            let message = format!("User with username \"{name}\" not found.");
            return Err(ConsoleError::Runtime(message).into_thrown());
        };
        let (id, email) = (arr::text(&user.id()?), arr::text(&user.read("email")?));
        let name = user.identifier()?;
        run_now(manager.remove(user.object()))?;
        run_now(manager.flush())?;
        Ok(format!("User \"{name}\" (ID: {id}, email: {email})"))
    })?;
    let message = format!("{deleted} was successfully deleted.");
    let mut style = SymfonyStyle::new(input, output)?;
    style.set_last_written(context.written);
    style.success(&[&message])?;
    Ok(SUCCESS)
}

fn configure_list(command: &mut Command) -> Result<()> {
    for (name, description, default) in [
        (
            "max-results",
            "Limits the number of users listed",
            "50".into(),
        ),
        (
            "send-to",
            "If set, the result is sent to the given email address",
            Value::Null,
        ),
    ] {
        let mode = Some(VALUE_OPTIONAL);
        let suggested = SuggestedValues::None;
        command.add_option(name, Shortcut::None, mode, description, default, suggested)?;
    }
    Ok(())
}

/// `execute()` of `ListUsersCommand`.
fn list(
    context: &mut Context<'_>,
    input: &mut Input,
    output: &mut dyn OutputInterface,
) -> Result<i64> {
    let limit = ops::to_int(&input.get_option("max-results")?);
    let rows = context.with_services(|services| {
        let users = first(services.manager(), limit)?;
        let row = |user: &User| -> Outcome<Row> {
            Ok(Row::cells([
                arr::text(&user.id()?),
                user.display_name()?,
                user.identifier()?,
                arr::text(&user.read("email")?),
                user.roles()?.join(", "),
            ]))
        };
        users.iter().map(row).collect::<Outcome<Vec<_>>>()
    })?;
    let mut buffer = BufferedOutput::new(None, false, None);
    let headers = ["ID", "Full Name", "Username", "Email", "Roles"];
    SymfonyStyle::new(input, &mut buffer)?.table(headers.map(Cell::from).into(), rows)?;
    let table = buffer.fetch();
    output.write(&table)?;
    if let Some(address) = Some(input.get_option("send-to")?).filter(|address| !address.is_null()) {
        context.with_services(|services| send(services, &table, &arr::text(&address)))?;
    }
    Ok(SUCCESS)
}

/// `sendReport()`.
fn send(services: &Services, table: &str, address: &str) -> Outcome<()> {
    let time = DateTimeImmutable::now().format("Y-m-d H:i:s");
    let mut mail = Email::new(None, None);
    let made = mail
        .from([SENDER])
        .and_then(|mail| mail.to([address]))
        .and_then(|mail| mail.subject(format!("app:list-users report ({time})")))
        .and_then(|mail| mail.text(Some(table.into()), "utf-8"))
        .map(|_| ());
    made.map_err(|error| ConsoleError::Runtime(error.message().to_owned()).into_thrown())?;
    services
        .send(mail)
        .map_err(|error| ConsoleError::Runtime(error.to_string()).into_thrown())
}

/// `execute()` of `ResetPasswordCommand`.
fn reset_password(
    context: &mut Context<'_>,
    input: &mut Input,
    output: &mut dyn OutputInterface,
) -> Result<i64> {
    let name = text_argument(input, "username")?.unwrap_or_default();
    let find = |services: &Services| {
        by_columns(services.manager(), vec![("username", name.as_str().into())])
    };
    let exists = context.with_services(|services| find(services).map(|user| user.is_some()))?;
    let mut style = SymfonyStyle::new(input, output)?;
    if !exists {
        style.error(&[&format!("No user found with username: {name}")])?;
        return Ok(FAILURE);
    }
    style.note(&[&format!("Changing password for user: {name}")])?;
    let password = arr::text(&style.ask_question(&password_question(context)?)?);
    context.with_services(|services| {
        if let Some(user) = find(services)? {
            services.set_password(&user, &password)?;
            store(services, &user)?;
        }
        Ok(())
    })?;
    style.success(&["Updated password."])?;
    Ok(SUCCESS)
}
