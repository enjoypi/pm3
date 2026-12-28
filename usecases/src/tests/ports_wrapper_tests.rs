use super::*;

#[test]
fn missing_backend_error_tells_the_operator_how_to_recover() {
    let err = SandboxError::NoBackend {
        app: "api".to_string(),
    };
    let message = err.to_string();
    assert!(
        message.starts_with("cannot confine app 'api'"),
        "got: {message}"
    );
    assert!(message.contains("bubblewrap"), "got: {message}");
    assert!(message.contains("danger-full-access"), "got: {message}");
}

#[test]
fn the_windows_refusals_name_the_app_and_the_way_out() {
    let app = "api".to_string();
    let cases = [
        (
            SandboxError::FullReadUnsupported { app: app.clone() },
            "readable_roots",
        ),
        (
            SandboxError::BatchScript {
                app: app.clone(),
                program: "C:/srv/run.bat".to_string(),
            },
            "'C:/srv/run.bat', run it as the arguments of cmd.exe /c",
        ),
        (
            SandboxError::UnsupportedPath {
                app: app.clone(),
                path: "//nas/share".to_string(),
            },
            "'//nas/share'",
        ),
        (
            SandboxError::ProgramUnavailable {
                app,
                program: "C:/srv/gone.exe".to_string(),
            },
            "'C:/srv/gone.exe' is not an executable file",
        ),
    ];
    for (error, hint) in cases {
        let message = error.to_string();
        assert!(
            message.starts_with("cannot confine app 'api'"),
            "got: {message}"
        );
        assert!(message.contains(hint), "got: {message}");
    }
}
