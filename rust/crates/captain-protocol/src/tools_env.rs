//! The variables a person's shell sets to say where their development tools are and how they work:
//! which JDK, which registry, where Docker listens. The daemon, the agents and the checks need them
//! just as that shell does: a build that works in the person's terminal failed in every task
//! ("`JAVA_HOME` is not set", 12/28).
//!
//! Only settings, never a key or a token, and nothing that names one (`AWS_PROFILE`). `NODE_OPTIONS`
//! is left out: an editor's terminal puts its debugger there.

use std::collections::BTreeMap;

pub const TOOLS_ENV: [&str; 68] = [
    // How programs read and write text.
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    // Where Docker listens with Colima, Rancher or Podman: without them tests find no Docker.
    "DOCKER_HOST",
    "DOCKER_CONTEXT",
    "DOCKER_CONFIG",
    "TESTCONTAINERS_HOST_OVERRIDE",
    "TESTCONTAINERS_DOCKER_SOCKET_OVERRIDE",
    "TESTCONTAINERS_RYUK_DISABLED",
    // Java, Kotlin, Android.
    "JAVA_HOME",
    "JAVA_TOOL_OPTIONS",
    "MAVEN_ARGS",
    "MAVEN_OPTS",
    "GRADLE_OPTS",
    "GRADLE_USER_HOME",
    "KOTLIN_HOME",
    "ANDROID_HOME",
    "ANDROID_SDK_ROOT",
    "ANDROID_NDK_HOME",
    "SDKMAN_DIR",
    // Go.
    "GOPATH",
    "GOROOT",
    "GOBIN",
    "GOFLAGS",
    "GOPROXY",
    "GOPRIVATE",
    "GONOPROXY",
    "GONOSUMDB",
    "GOSUMDB",
    "GOTOOLCHAIN",
    // Rust.
    "CARGO_HOME",
    "RUSTUP_HOME",
    // JavaScript.
    "NVM_DIR",
    "FNM_DIR",
    "VOLTA_HOME",
    "PNPM_HOME",
    "BUN_INSTALL",
    "NPM_CONFIG_REGISTRY",
    "npm_config_registry",
    "COREPACK_NPM_REGISTRY",
    "NODE_USE_SYSTEM_CA",
    "PLAYWRIGHT_BROWSERS_PATH",
    "PUPPETEER_EXECUTABLE_PATH",
    "CHROME_BIN",
    // Python.
    "PYENV_ROOT",
    "PIP_INDEX_URL",
    "PIP_EXTRA_INDEX_URL",
    "PIP_CERT",
    "UV_INDEX_URL",
    "UV_DEFAULT_INDEX",
    // Ruby, .NET, Flutter.
    "RBENV_ROOT",
    "GEM_HOME",
    "BUNDLE_PATH",
    "DOTNET_ROOT",
    "FLUTTER_ROOT",
    // Several languages.
    "ASDF_DIR",
    "ASDF_DATA_DIR",
    "MISE_DATA_DIR",
    // C libraries and compilers.
    "HOMEBREW_PREFIX",
    "DEVELOPER_DIR",
    "SDKROOT",
    "PKG_CONFIG_PATH",
    "LIBRARY_PATH",
    "CPATH",
    "CFLAGS",
    "CPPFLAGS",
    "CXXFLAGS",
    "LDFLAGS",
];

/// `https://user:password@host/…`, as registries are often written.
fn signs_in(value: &str) -> bool {
    value.split("://").skip(1).any(|rest| {
        rest.split(['/', ' ', ','])
            .next()
            .is_some_and(|host| host.contains('@'))
    })
}

/// The tool settings of `host` that agents and checks get. An address with a password in it stays
/// with the daemon, whose setup commands are the person's own.
#[must_use]
pub fn tools_env(host: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    TOOLS_ENV
        .iter()
        .filter_map(|k| Some(((*k).to_owned(), host.get(*k)?.clone())))
        .filter(|(_, v)| !v.is_empty() && !signs_in(v))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_go_on_and_passwords_do_not() {
        let host = [
            ("JAVA_HOME", "/jdk"),
            ("GOPROXY", "https://go.example.com,direct"),
            ("PIP_INDEX_URL", "https://me:pw@pip.example.com/simple"),
            (
                "PIP_EXTRA_INDEX_URL",
                "https://a.example.com/x https://t@b.example.com/x",
            ),
            ("UV_INDEX_URL", "https://uv.example.com/@scope/simple"),
            ("GOFLAGS", ""),
            ("NPM_TOKEN", "t"),
        ];
        let host = host.map(|(k, v)| (k.to_owned(), v.to_owned())).into();
        let got = tools_env(&host);
        let names: Vec<_> = got.keys().map(String::as_str).collect();
        assert_eq!(names, ["GOPROXY", "JAVA_HOME", "UV_INDEX_URL"]);
    }
}
