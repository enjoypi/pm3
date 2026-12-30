use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};

pub fn lift_open_file_limit() {
    let Rlimit { maximum, .. } = getrlimit(Resource::Nofile);
    let lifted = Rlimit {
        current: maximum,
        maximum,
    };
    let outcome = setrlimit(Resource::Nofile, lifted);
    tracing::info!(
        name: "pm3.daemon.open_file_limit_requested",
        {
            pm3.open_file_limit = maximum,
            error.type = outcome.is_err().then_some("rustix::io::Errno"),
            exception.message = outcome.as_ref().err().map(display),
        },
        "pm3 daemon asked for the open file limit to be lifted to its hard cap",
    );
}

#[cfg(test)]
#[path = "tests/fd_limit_tests.rs"]
mod tests;
