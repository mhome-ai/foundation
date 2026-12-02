# Android custody JVM fixture

This isolated, unpublished Cargo workspace tests the actual production adapter
source via a path module. It is not an Android emulator or hardware qualification.
Use a JDK (21 in CI); ordinary Foundation builds do not require it.

Run `cargo test --locked --manifest-path tests/android-keystore/Cargo.toml` from
an owned source worktree through the workspace build guard. CI and tagged crypto
publication also run this suite and compile the Android target. Fixtures use
only newly generated fictional keys and temporary directories.
