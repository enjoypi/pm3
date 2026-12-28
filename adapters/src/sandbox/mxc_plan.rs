use super::mxc::{MxcPolicy, encloses};

const TEMP_VARIABLES: [&str; 2] = ["TEMP", "TMP"];
const TEMP_DIRECTORY: &str = ".tmp";

pub fn decode_policy(raw: &str) -> Result<MxcPolicy, serde_json::Error> {
    serde_json::from_str(raw)
}

#[must_use]
pub fn for_directory(
    mut policy: MxcPolicy,
    directory: &str,
    exists: &dyn Fn(&str) -> bool,
) -> MxcPolicy {
    policy.readonly.retain(|path| exists(path));
    if !is_writable(&policy, directory) {
        policy.readonly.push(directory.to_string());
    }
    policy
}

#[must_use]
pub fn private_temp(
    policy: &MxcPolicy,
    directory: &str,
    environment: &[(String, String)],
) -> Option<String> {
    let declared = environment.iter().any(|(name, _value)| {
        TEMP_VARIABLES
            .iter()
            .any(|known| name.eq_ignore_ascii_case(known))
    });
    if declared {
        return None;
    }
    is_writable(policy, directory)
        .then(|| format!("{}\\{TEMP_DIRECTORY}", directory.trim_end_matches('\\')))
}

#[must_use]
pub fn with_temp(
    mut environment: Vec<(String, String)>,
    temp: Option<&str>,
) -> Vec<(String, String)> {
    let Some(temp) = temp else {
        return environment;
    };
    environment.extend(TEMP_VARIABLES.map(|name| (name.to_string(), temp.to_string())));
    environment
}

#[must_use]
pub fn command_line(program: &str, args: &[String]) -> String {
    let mut line = format!("\"{program}\"");
    for arg in args {
        line.push(' ');
        line.push_str(&quoted(arg));
    }
    line
}

fn quoted(arg: &str) -> String {
    let mut escaped = String::with_capacity(arg.len());
    let mut backslashes = 0;
    for letter in arg.chars() {
        if letter == '"' {
            escaped.push_str(&"\\".repeat(backslashes + 1));
        }
        backslashes = if letter == '\\' { backslashes + 1 } else { 0 };
        escaped.push(letter);
    }
    if arg.is_empty() || arg.contains([' ', '\t']) {
        return format!("\"{escaped}{}\"", "\\".repeat(backslashes));
    }
    escaped
}

fn is_writable(policy: &MxcPolicy, directory: &str) -> bool {
    policy
        .readwrite
        .iter()
        .any(|root| encloses(root, directory))
}

#[cfg(test)]
#[path = "../tests/sandbox_mxc_plan_tests.rs"]
mod tests;
